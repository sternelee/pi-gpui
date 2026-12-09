// Pi GPUI, in TSX. The layout is the desktop app's: a title bar, a left dock of
// sessions, the open session or page, a right dock of files and changes. The
// backend is Rust (`ext/pi-gpui-native`, over `crates/pi-core`), the same code
// the gpui build links.

import {
  computed,
  effect,
  ErrorBoundary,
  keymap,
  mount,
  Picker,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { Window } from "nsh/desktop";
import type { PasteEvent } from "nsh";
import { Backend, Plugins, Session, Updater } from "pi-gpui-native";

import { base64Of, isImagePath, nameOf, pathOfFileUrl, withAttachment, type Attachment } from "./src/lib/attachments";

import { AYU_DARK, AYU_LIGHT, type ThemeColors } from "./src/lib/theme";
import { APP_VERSION } from "./src/lib/version";
import { TitleBar, type ChatStatus, type UpdateChip } from "./src/views/TitleBar";
import { TabBar, type Tab } from "./src/views/TabBar";
import { Dock, type PanelKind } from "./src/views/Dock";
import { SessionsPanel, type WorkspaceEntry } from "./src/views/SessionsPanel";
import { FilesPanel, type FileEntry } from "./src/views/FilesPanel";
import { DiffPanel, type FileDiff } from "./src/views/DiffPanel";
import { ChatView } from "./src/views/ChatView";
import { NoticeBar } from "./src/views/NoticeBar";
import { Placeholder } from "./src/views/Placeholder";
import { SettingsPage, type SettingsSection, type SettingsState, type UpdateState } from "./src/views/SettingsPage";
import { SearchPage, type SearchHit } from "./src/views/SearchPage";
import { SessionTree, TreeShortcuts, type TreeLine } from "./src/views/SessionTree";
import {
  PluginPromptCard,
  type FormAnswer,
  type Prompt as PluginPrompt,
} from "./src/views/PluginPrompt";
import type { ChatRow, SessionLink } from "./src/views/ChatRows";
import {
  COMMAND_NAMES,
  completion,
  matching,
  parse,
  runsOnEnter,
  typedQuery,
  type SlashCommand,
} from "./src/lib/slash";

/** What the main column shows. */
type Page = "chat" | "settings" | "search";

/** Puts what a paste carried into the message: an image, or any other file,
 * becomes a path in the text, which is what the model reads with its own
 * tools. The words the paste carried are the field's own business; these land
 * after them, which is why the first thing here waits a tick. */
async function attachPasted(
  event: PasteEvent,
  out: { add: (attachment: Attachment) => void; tell: (text: string) => void },
) {
  for (const file of event.files) {
    try {
      const bytes = base64Of(new Uint8Array(await file.arrayBuffer()));
      const image = file.type.startsWith("image/");
      const path = image
        ? Backend.attachImage(bytes, file.type)
        : Backend.attachBytes(bytes, file.name);
      if (path) out.add({ label: image ? "Image" : file.name, path, image });
      else out.tell(`Could not keep ${file.name} where the model can read it.`);
    } catch {
      out.tell(`Could not read ${file.name}.`);
    }
  }
  for (const uri of event.uris) {
    const original = pathOfFileUrl(uri);
    const path = Backend.attachFile(original);
    if (path) out.add({ label: nameOf(original), path, image: isImagePath(original) });
    else out.tell("Could not link that file.");
  }
  for (const file of event.tooLarge) {
    out.tell(`${file.name} is too large to paste; its path is enough for the model.`);
  }
}

/** The sessions a tool call points at, as the backend checked them. */
function linksOf(name: string, args: unknown, details: unknown): SessionLink[] {
  try {
    return JSON.parse(
      Backend.sessionLinks(name, JSON.stringify(args), JSON.stringify(details)),
    );
  } catch {
    return [];
  }
}

/** One octet event, folded into the transcript. */
function applyEvent(rows: ChatRow[], event: any): ChatRow[] {
  const next = rows.slice();
  switch (event.kind) {
    case "delta": {
      const last = next[next.length - 1];
      if (last && last.kind === "assistant" && last.streaming) {
        next[next.length - 1] = { ...last, text: last.text + event.text };
      } else {
        next.push({
          kind: "assistant",
          text: event.text,
          streaming: true,
          thinking: [],
        } as ChatRow);
      }
      return next;
    }
    case "tool_started":
      next.push({
        kind: "tool",
        name: event.name,
        detail: event.detail ?? "",
        status: "running",
        output: "",
        expanded: true,
      } as ChatRow);
      return next;
    case "tool_finished": {
      for (let i = next.length - 1; i >= 0; i -= 1) {
        const row = next[i];
        if (row.kind === "tool" && row.status === "running") {
          next[i] = {
            ...row,
            status: event.failed ? "failed" : "done",
            output: event.output ?? "",
            timing: event.duration ? `${Math.round(event.duration / 100) / 10} s` : undefined,
            links: linksOf(row.name, event.args ?? {}, event.details ?? {}),
          } as ChatRow;
          break;
        }
      }
      return next;
    }
    case "turn_finished":
      for (let i = 0; i < next.length; i += 1) {
        const row = next[i];
        if (row.kind === "assistant" && row.streaming) {
          next[i] = { ...row, streaming: false } as ChatRow;
        }
      }
      return next;
    case "failed":
      next.push({ kind: "notice", tone: "error", text: event.text } as ChatRow);
      return next;
    case "approval":
      next.push({
        kind: "approval",
        id: event.id,
        prompt: event.prompt,
        detail: event.detail ?? undefined,
        effect: event.effect ?? "other",
      } as ChatRow);
      return next;
    case "denied":
      next.push({
        kind: "notice",
        tone: "warning",
        text: `${event.name} was not allowed: ${event.text}`,
      } as ChatRow);
      return next;
    default:
      return next;
  }
}

/** A session file's transcript, as the rows the list draws. */
function readTranscript(path: string): ChatRow[] {
  let stored: any[] = [];
  try {
    stored = JSON.parse(Backend.transcript(path));
  } catch {
    return [];
  }
  const out: ChatRow[] = [];
  for (const entry of stored) {
    if (entry.kind === "user" || entry.kind === "assistant") {
      if (entry.text) {
        out.push({
          kind: entry.kind,
          text: entry.text,
          steering: false,
          streaming: false,
          thinking: entry.thinking ?? [],
        } as ChatRow);
      }
      for (const tool of entry.tools ?? []) {
        if (!tool.name) continue;
        out.push({
          kind: "tool",
          name: tool.name,
          detail: tool.detail ?? "",
          status: tool.failed ? "failed" : "done",
          output: tool.output ?? "",
          expanded: false,
        } as ChatRow);
      }
    } else if (entry.kind === "summary") {
      out.push({
        kind: "summary",
        headline: entry.headline,
        detail: entry.detail,
        expanded: false,
      } as ChatRow);
    }
  }
  return out;
}

/** The dock widths the desktop app starts with, as `src/dock.rs`. */
const LEFT_DOCK_WIDTH = 272;
const RIGHT_DOCK_WIDTH = 360;

/** The updater's status as JSON, read as the interface names it. */
function unwrapUpdate(json: string): UpdateState {
  try {
    const parsed = JSON.parse(json) as {
      state?: string;
      version?: string;
      message?: string;
      installed?: boolean;
    };
    return {
      state: (parsed.state as UpdateState["state"]) ?? "idle",
      version: parsed.version,
      message: parsed.message,
      installed: parsed.installed,
    };
  } catch {
    return { state: "idle" };
  }
}

/** What the strip says about a check the user asked for. */
function updateMessage(update: UpdateState): string {
  switch (update.state) {
    case "ready":
      return `Pi GPUI ${update.version ?? ""} is downloaded. Restart to use it.`;
    case "failed":
      return update.message ?? "Could not check for updates.";
    default:
      return `Pi GPUI ${APP_VERSION} is up to date.`;
  }
}

function App() {
  // The theme follows the system unless the settings say otherwise.
  const dark = signal(true);
  const colors: ThemeColors = dark() ? AYU_DARK : AYU_LIGHT;

  // What the main column shows, and the settings page's own state.
  // As the hub opens: the chat page, whose placeholder says how to start. The
  // settings page is a layer over it (⌘,), not where the app begins.
  const page = signal<Page>("chat");
  const section = signal<SettingsSection>("Appearance");
  // Read once from Rust: the settings file, and where things live.
  const settingsJson = JSON.parse(Backend.settings()) as Record<string, unknown>;
  const stored = settingsJson as unknown as {
    theme: string;
    uiFont: string;
    agentSize: number;
    codeFont: string;
    codeSize: number;
  };
  // The plugins: what they declare, and the commands that asked to sit in the
  // message field. The host starts a plugin on first use.
  const plugins = new Plugins();
  const pluginCatalog = signal<{
    commands: {
      id: string;
      pluginId: string;
      title: string;
      icon: string;
      keybinding?: string;
      inComposer: boolean;
    }[];
    settings: {
      key: string;
      pluginId: string;
      title: string;
      description: string;
      kind: { type: string; min?: number; max?: number; options?: string[] };
      default: unknown;
    }[];
    errors: string[];
  }>({ commands: [], settings: [], errors: [] });

  // The questions plugins are waiting on, and what the user has given so far.
  const prompts = signal<PluginPrompt[]>([]);
  const promptValues = signal<Record<string, string>>({});
  const promptRevealed = signal<Record<string, boolean>>({});
  const promptAnswers = signal<Record<string, FormAnswer[]>>({});

  const readPrompts = () => {
    try {
      prompts.set(JSON.parse(plugins.prompts()));
    } catch {
      prompts.set([]);
    }
  };

  const readPlugins = () => {
    try {
      pluginCatalog.set(JSON.parse(plugins.catalog()));
    } catch {
      pluginCatalog.set({ commands: [], settings: [], errors: [] });
    }
  };
  readPlugins();
  plugins.startStartup();

  const readExtensions = () => {
    try {
      const bundles = JSON.parse(Backend.extensions());
      return {
        installed: bundles.installed ?? [],
        official: bundles.official ?? [],
      };
    } catch {
      return { installed: [], official: [] };
    }
  };
  const extensions = signal(readExtensions());

  // The values the plugin settings hold, as the settings file keeps them: a
  // plugin's own are the top-level keys named `<plugin>.<key>`.
  const pluginValues = signal<Record<string, unknown>>(
    Object.fromEntries(
      Object.entries(settingsJson).filter(([key]) => key.includes(".")),
    ),
  );

  // Writes one of them, then shows what the file now holds.
  const writePluginValue = (key: string, value: unknown) => {
    if (!Backend.setSetting(key, JSON.stringify(value))) {
      notice.set({ tone: "error", text: `Could not save ${key}.` });
      return;
    }
    pluginValues.update((values) => ({ ...values, [key]: value }));
    settings.update((state) => ({
      ...state,
      pluginValues: { ...state.pluginValues, [key]: value },
    }));
  };

  // A command a plugin declared, run in the workspace the docks show.
  const runPluginCommand = (id: string) => {
    const error = plugins.runCommand(id, workspaces()[0]?.path ?? "", activeSession() ?? "");
    if (error) notice.set({ tone: "error", text: error });
  };

  const settings = signal<SettingsState>({
    theme: stored.theme,
    uiFont: stored.uiFont,
    agentSize: stored.agentSize,
    codeFont: stored.codeFont,
    codeSize: stored.codeSize,
    settingsPath: Backend.settingsPath(),
    dataDirectory: Backend.dataDirectory(),
    appVersion: APP_VERSION,
    octetVersion: Backend.octetVersion(),
    pluginCount: 0,
    installedExtensions: extensions().installed,
    officialExtensions: extensions().official,
    pluginSettings: pluginCatalog().settings,
    pluginCommands: pluginCatalog().commands,
    pluginValues: pluginValues(),
    pluginErrors: pluginCatalog().errors,
  });

  // The docks: which are open, and which panel each shows.
  const leftDock = signal(true);
  const rightDock = signal(false);
  const leftPanel = signal<PanelKind>("sessions");
  const rightPanel = signal<PanelKind>("files");

  // The transcript and the field. `live` is the octet session the open tab
  // drives; its events are drained on a timer while a run is going.
  const rows = signal<ChatRow[]>([]);
  const live = { current: null as Session | null };
  const poll = { handle: 0 as number };
  const draft = signal("");
  // What the message carries besides its words. They are kept apart from the
  // field, which owns the typing: a paste puts them here, and sending joins
  // them onto the text as paths the model reads.
  const attached = signal<Attachment[]>([]);
  const running = signal(false);
  const detailsExpanded = signal(true);

  // The sidebar: the workspaces octet has sessions for, and their sessions.
  // Both come from Rust, which reads the same files the desktop app does.
  // The system's picker gives a path; octet's store is read again so the new
  // project's sessions show up.
  const addWorkspace = async () => {
    try {
      const picked = await Picker.pickFiles({ multiple: false });
      const file = picked[0];
      if (!file) return;
      const path = (file as any).path ?? (file as any).uri ?? "";
      if (!path) return;
      const name = path.split("/").filter(Boolean).pop() ?? path;
      const sessions = JSON.parse(Backend.sessions(path, 50)) as {
        id: string;
        title: string;
        age: string;
      }[];
      workspaces.set([
        ...workspaces(),
        {
          path,
          name,
          expanded: true,
          refreshing: false,
          running: false,
          loading: false,
          sessions: sessions.map((session) => ({
            id: session.id,
            title: session.title,
            age: session.age,
            open: false,
            running: false,
            hidden: false,
          })),
        },
      ]);
    } catch {
      // The picker was cancelled or refused; nothing to add.
    }
  };

  const loadWorkspaces = (): WorkspaceEntry[] => {
    const rows = JSON.parse(Backend.workspaces()) as {
      path: string;
      name: string;
      sessions: number;
    }[];
    return rows.map((row) => {
      const sessions = JSON.parse(Backend.sessions(row.path, 50)) as {
        id: string;
        title: string;
        age: string;
      }[];
      return {
        path: row.path,
        name: row.name,
        expanded: true,
        refreshing: false,
        running: false,
        loading: false,
        sessions: sessions.map((session) => ({
          id: session.id,
          title: session.title,
          age: session.age,
          open: false,
          running: false,
          hidden: false,
        })),
      };
    });
  };
  const workspaces = signal<WorkspaceEntry[]>(loadWorkspaces());
  const activeSession = signal<string | undefined>(undefined);
  const renaming = signal<string | undefined>(undefined);
  const renameDraft = signal("");

  // The names the user gave sessions, kept in the app's own storage.
  const names = signal<Record<string, string>>({});
  Storage.getItem("session-names")
    .then((stored) => {
      if (stored) names.set(JSON.parse(stored));
    })
    .catch(() => {
      // Nothing saved yet.
    });

  // The right dock's contents, read from the workspace when a session opens.
  const files = signal<FileEntry[]>([]);
  const diffs = signal<FileDiff[]>([]);
  const expandedDiffs = signal<Record<string, boolean>>({});
  const dockWorkspace = signal("");

  const loadDock = (workspace: string) => {
    if (!workspace) return;
    dockWorkspace.set(workspace);
    let entries: FileEntry[] = [];
    try {
      entries = JSON.parse(Backend.directory(workspace, workspace));
    } catch {
      entries = [];
    }
    files.set(entries.map((entry) => ({ ...entry, depth: 0, expanded: false })));
    let changed: FileDiff[] = [];
    try {
      changed = JSON.parse(Backend.changes(workspace));
    } catch {
      changed = [];
    }
    diffs.set(changed);
  };

  // Search: the query, its three toggles, and what came back.
  const searchQuery = signal("");
  const searchHits = signal<SearchHit[]>([]);
  const searchCase = signal(false);
  const searchWord = signal(false);
  const searchRegex = signal(false);
  const searchError = signal<string | undefined>(undefined);

  const runSearch = () => {
    const text = searchQuery().trim();
    if (text.length === 0) {
      searchHits.set([]);
      searchError.set(undefined);
      return;
    }
    try {
      const hits = JSON.parse(
        Backend.search(
          JSON.stringify({
            text,
            caseSensitive: searchCase(),
            wholeWord: searchWord(),
            regex: searchRegex(),
          }),
        ),
      ) as SearchHit[];
      searchHits.set(hits);
      searchError.set(undefined);
    } catch (error) {
      searchHits.set([]);
      searchError.set(String(error));
    }
  };

  // The open tabs, in order.
  const tabs = signal<Tab[]>([]);

  // The session tree: every branch of the open session, and which line is
  // selected. ⌘⇧T opens it; the arrows move; Enter goes there.
  const treeOpen = signal(false);
  // The message field itself, so the tree can take the keys from it.
  const field: { node?: { focus: () => void; blur: () => void } } = {};
  const treeLines = signal<TreeLine[]>([]);
  const treeSelected = signal(0);

  const openTree = () => {
    const id = activeSession();
    if (!id) return;
    try {
      const lines = JSON.parse(Backend.sessionTree(id)) as TreeLine[];
      treeLines.set(lines);
      const current = lines.findIndex((line) => line.current);
      treeSelected.set(current >= 0 ? current : Math.max(0, lines.length - 1));
    } catch {
      treeLines.set([]);
      treeSelected.set(0);
    }
    treeOpen.set(true);
  };

  // A strip under the tab bar for what the app has to say: a failure, or what
  // just happened. Dismissed by its own button.
  const notice = signal<{ tone: "info" | "warning" | "error"; text: string } | undefined>(
    undefined,
  );

  // The updater: this repository's releases, checked in the background and
  // staged beside the app, and what this launch replaced. Its status is read
  // on a timer, so a download that starts in the background shows up.
  const updater = new Updater(APP_VERSION);
  const update = signal<UpdateState>(unwrapUpdate(updater.status()));
  const updatePoll = { started: false };

  // Reads where the update stands, and the result of a check the user asked
  // for once, which is the only thing a check says out loud. The signal is
  // set only when it changed: a read that sets it every second would redraw
  // the app every second.
  const readUpdate = () => {
    const status = updater.status();
    if (status) {
      const next = unwrapUpdate(status);
      const current = update();
      if (
        next.state !== current.state ||
        next.version !== current.version ||
        next.message !== current.message
      ) {
        update.set(next);
      }
    }
    const manual = updater.takeManualResult();
    if (!manual) return;
    const result = unwrapUpdate(manual);
    notice.set({
      tone: result.state === "failed" ? "error" : "info",
      text: updateMessage(result),
    });
  };

  // The two ways to act on an update: ask again, or start what was staged.
  const checkForUpdates = () => {
    updater.check(true);
    readUpdate();
  };

  // Starting a staged update stops whatever is running, so while pi is working
  // the press is asked for twice, as the desktop app asks it once more.
  const restartArmed = { until: 0 };
  const restartToUpdate = () => {
    if (running() && Date.now() > restartArmed.until) {
      restartArmed.until = Date.now() + 5000;
      notice.set({
        tone: "warning",
        text: "pi is still working. Press again to restart anyway.",
      });
      return;
    }
    restartArmed.until = 0;
    const error = updater.restart(true);
    if (error) notice.set({ tone: "error", text: error });
  };

  // The title bar's chip, while there is something it can say: the download as
  // it happens, and the restart once the app is staged.
  const titleUpdate = (): UpdateChip | undefined => {
    const current = update();
    if (current.state !== "downloading" && current.state !== "ready") return undefined;
    return { state: current.state, version: current.version ?? "" };
  };

  // Checks once the window has settled and then every six hours, as the
  // desktop app does, and says what this launch replaced.
  if (!updatePoll.started) {
    updatePoll.started = true;
    const previous = updater.takeUpdatedFrom();
    if (previous) {
      notice.set({
        tone: "info",
        text: `Updated to Pi GPUI ${APP_VERSION} (from ${previous}).`,
      });
    }
    setTimeout(() => updater.check(false), 15_000);
    setInterval(() => updater.check(false), 6 * 60 * 60 * 1000);
    setInterval(readUpdate, 1000);
  }

  // The slash menu's rows for the text being typed: a `/name` with no
  // whitespace, minus the text Escape dismissed it for.
  const slashMatches = (): SlashCommand[] => {
    if (pickerOpen() || thinkingOpen()) return [];
    const text = draft();
    if (slashDismissed() === text) return [];
    const query = typedQuery(text);
    return query === undefined ? [] : matching(query);
  };

  // One of the app's commands, as `run_builtin` in `src/chat.rs` has them.
  const runSlash = (name: string, args: string) => {
    switch (name) {
      case "compact": {
        const session = live.current;
        if (!session) {
          notice.set({ tone: "info", text: "Start a session before compacting it." });
          return;
        }
        if (!session.compact()) {
          notice.set({ tone: "error", text: "Could not compact." });
          return;
        }
        notice.set({ tone: "info", text: "Compacting…" });
        startPolling();
        return;
      }
      case "tree":
        openTree();
        return;
      case "model":
        pickerOpen.set(true);
        return;
      case "new": {
        const workspace = workspaces()[0]?.path;
        if (workspace) newSession(workspace);
        return;
      }
      case "session":
        refreshUsage();
        usageOpen.set(true);
        return;
      default:
        // Not one of ours: it goes to the session as a prompt, as pi's own
        // commands would.
        notice.set({ tone: "info", text: `Unknown command: /${name}` });
    }
  };

  // Enter or a click on a row: commands with optional arguments run now, the
  // rest only get their name completed so arguments can follow.
  const acceptSlash = (command: SlashCommand) => {
    slashDismissed.set(undefined);
    slashHighlight.set(0);
    if (runsOnEnter(command)) {
      draft.set("");
      runSlash(command.name, "");
    } else {
      draft.set(completion(command));
    }
  };

  const moveSlash = (delta: number) => {
    const count = slashMatches().length;
    if (count === 0) return;
    slashHighlight.set((slashHighlight() + delta + count) % count);
  };

  // What a submitted draft means: a command, or a message.
  const submitDraft = () => {
    const matches = slashMatches();
    if (matches.length > 0) {
      const command = matches[Math.min(slashHighlight(), matches.length - 1)];
      if (command) {
        acceptSlash(command);
        return;
      }
    }
    const text = attached()
      .reduce((message, attachment) => withAttachment(message, attachment.path), draft().trim());
    if (text.length === 0) return;
    const command = parse(text);
    if (command && COMMAND_NAMES.has(command.name)) {
      draft.set("");
      runSlash(command.name, command.arguments);
      return;
    }
    const steering = running();
    if (!live.current) {
      const workspace = workspaces()[0]?.path ?? "";
      if (!workspace) return;
      const session = new Session();
      session.start(workspace, activeSession() ?? "", modelId());
      live.current = session;
      readChips(session);
    }
    if (!live.current.prompt(text, steering)) return;
    rows.set([...rows(), { kind: "user", text, steering } as ChatRow]);
    draft.set("");
    attached.set([]);
    running.set(true);
    startPolling();
  };

  // What the composer shows about the run: the model, its thinking level, and
  // how much of the context window is used.
  const modelName = signal("octet");
  const thinking = signal<string | undefined>(undefined);
  const usage = signal(0);
  const usageDetail = signal<{
    contextTokens?: number;
    contextWindow?: number;
    input?: number;
    output?: number;
    cost?: number;
  }>({});
  const usageOpen = signal(false);
  const pickerOpen = signal(false);
  // The slash menu: which command is lit, and the text Escape dismissed it for.
  const slashHighlight = signal(0);
  const slashDismissed = signal<string | undefined>(undefined);
  // The model chip: the catalog id behind the name, and the thinking level
  // the session is on (octet's selector, not the label).
  const modelId = signal("");
  const thinkingLevels = signal<{ label: string; value: string }[]>([]);
  const thinkingValue = signal<string | undefined>(undefined);
  const thinkingOpen = signal(false);
  const models = signal<{ id: string; name: string; provider: string }[]>([]);

  // octet's catalog, read once for the model picker.
  try {
    models.set(JSON.parse(Backend.models()));
  } catch {
    models.set([]);
  }

  const modelNameOf = (id: string) =>
    models().find((model) => model.id === id)?.name ?? id;

  // Both chips, read back from the session: heartbeats do not carry them.
  const readChips = (session: any) => {
    try {
      const id = session.model();
      modelId.set(id);
      modelName.set(modelNameOf(id));
      thinkingLevels.set(JSON.parse(session.reasoningLevels()));
      const value = session.reasoning();
      thinkingValue.set(value);
      thinking.set(thinkingLevels().find((level) => level.value === value)?.label);
    } catch {
      // A session that has not answered yet keeps the last chips.
    }
  };

  const refreshUsage = () => {
    const session = live.current;
    if (!session) return;
    try {
      const totals = JSON.parse(session.usage());
      usageDetail.set(totals);
      const used = totals.contextTokens ?? 0;
      const window = totals.contextWindow ?? 0;
      usage.set(window > 0 ? Math.min(1, used / window) : 0);
    } catch {
      // A session that has not written yet has no usage.
    }
  };

  // Opens a session file a fork wrote: it is a session like any other, and the
  // next message starts octet on it.
  const openFork = (file: string, text: string) => {
    rows.set(readTranscript(file));
    page.set("chat");
    live.current = null;
    running.set(false);
    if (text) draft.set(text);
    activeSession.set(file);
    const workspace = workspaces()[0]?.path ?? "";
    tabs.set([...tabs(), { id: file, workspace, title: "Fork", status: "ready" }]);
  };

  // Drains the live session's events once. One event can move the head in the
  // tree, write a fork, or compact the history — each rewrites the session
  // file, so the transcript is read again rather than patched.
  const drainOnce = () => {
    const session = live.current;
    if (!session) return false;
    let events: any[] = [];
    try {
      events = JSON.parse(session.drain());
    } catch {
      return false;
    }
    if (events.length === 0) return false;
    let next = rows();
    let finished = false;
    let chips = false;
    let reload = false;
    let moved: string | undefined;
    let fork: { file: string; text: string } | undefined;
    for (const event of events) {
      if (event.kind === "model" || event.kind === "reasoning") {
        chips = true;
        continue;
      }
      // A move or a fork is octet's answer to a command, not a row: the file
      // is the truth, so it is read again.
      if (event.kind === "tree_moved") {
        moved = event.text;
        reload = true;
        finished = true;
        continue;
      }
      if (event.kind === "compacted") {
        reload = true;
        finished = true;
        continue;
      }
      if (event.kind === "forked") {
        fork = { file: event.file, text: event.text };
        finished = true;
        continue;
      }
      next = applyEvent(next, event);
      if (
        event.kind === "turn_finished" ||
        event.kind === "failed" ||
        event.kind === "settled"
      ) {
        finished = true;
      }
    }
    if (reload) next = readTranscript(activeSession() ?? "");
    if (moved) draft.set(moved);
    rows.set(next);
    if (chips) readChips(session);
    refreshUsage();
    readPrompts();
    if (fork) openFork(fork.file, fork.text);
    if (finished) {
      running.set(false);
      clearInterval(poll.handle);
      poll.handle = 0;
      const failure = events.find((event) => event.kind === "failed");
      if (failure) notice.set({ tone: "error", text: failure.text });
    }
    return finished;
  };

  // Drains the live session's events while a run is going. One timer, cleared
  // when the turn ends.
  const startPolling = () => {
    if (poll.handle) return;
    poll.handle = setInterval(() => {
      if (!live.current) {
        clearInterval(poll.handle);
        poll.handle = 0;
        return;
      }
      drainOnce();
    }, 120) as unknown as number;
  };

  // The tree's Enter, alt-Enter and cmd-Enter, as `src/chat.rs` binds them: the
  // head moves to the selected entry, with a summary of the branch it leaves
  // behind when asked, or a fork of it is written.
  const moveInTree = (summarize: boolean) => {
    if (!treeOpen()) return;
    const line = treeLines()[treeSelected()];
    treeOpen.set(false);
    if (!line) return;
    if (line.current && line.kind !== "user") return;
    const session = live.current;
    if (!session) {
      notice.set({ tone: "info", text: "Start a session before moving in its tree." });
      return;
    }
    if (running()) {
      notice.set({ tone: "info", text: "Wait until the run finishes, then move in the tree." });
      return;
    }
    const error = session.navigate(line.id, summarize);
    if (error) {
      notice.set({ tone: "error", text: error });
      return;
    }
    startPolling();
  };

  const forkInTree = () => {
    if (!treeOpen()) return;
    const line = treeLines()[treeSelected()];
    treeOpen.set(false);
    if (!line || line.kind !== "user") return;
    const session = live.current;
    if (!session) return;
    if (running()) {
      notice.set({ tone: "info", text: "Wait until the run finishes, then fork." });
      return;
    }
    const error = session.fork(line.parent ?? "", line.text);
    if (error) {
      notice.set({ tone: "error", text: error });
      return;
    }
    startPolling();
  };

  // Switching to the n-th open tab, and starting a session on a project: the
  // shortcuts and the buttons both use these.
  const openTab = (index: number) => {
    const tab = tabs()[index];
    if (!tab) return;
    activeSession.set(tab.id);
    page.set("chat");
    rows.set(readTranscript(tab.id));
  };

  const newSession = (path: string) => {
    rows.set([]);
    page.set("chat");
    live.current = null;
    const session = new Session();
    const file = session.start(path, "", modelId());
    live.current = session;
    readChips(session);
    activeSession.set(file);
    tabs.set([
      ...tabs(),
      { id: file, workspace: path, title: "New session", status: "ready" },
    ]);
  };

  // The app's shortcuts, as `src/hub.rs` and `src/chat.rs` bind them.
  keymap.bind({
    "mod+,": () => page.set("settings"),
    "mod+b": () => leftDock.set(!leftDock()),
    "mod+r": () => rightDock.set(!rightDock()),
    "mod+n": () => {
      const workspace = workspaces()[0]?.path;
      if (workspace) newSession(workspace);
    },
    "mod+w": () => {
      const id = activeSession();
      if (!id) return;
      tabs.set(tabs().filter((tab) => tab.id !== id));
      activeSession.set(undefined);
      rows.set([]);
    },
    "mod+shift+e": () => detailsExpanded.set(!detailsExpanded()),
    "mod+shift+r": () => workspaces.set(loadWorkspaces()),
    "mod+shift+f": () => page.set("search"),
    "mod+shift+m": () => pickerOpen.set(!pickerOpen()),
    "mod+shift+t": () => (treeOpen() ? treeOpen.set(false) : openTree()),
    "mod+1": () => openTab(0),
    "mod+2": () => openTab(1),
    "mod+3": () => openTab(2),
    "mod+4": () => openTab(3),
    "mod+5": () => openTab(4),
    "mod+6": () => openTab(5),
    "mod+7": () => openTab(6),
    "mod+8": () => openTab(7),
    "mod+9": () => openTab(8),
  });

  // Escape is the app's own, even while the field has the focus: the field
  // would otherwise take it first and the menu could never close.
  keymap.bind(
    {
      escape: () => {
        // The slash menu first: Escape closes it without leaving the page.
        if (slashMatches().length > 0) {
          slashDismissed.set(draft());
          return;
        }
        if (treeOpen()) {
          treeOpen.set(false);
          return;
        }
        if (page() !== "chat") {
          page.set("chat");
          return;
        }
        if (running()) {
          live.current?.cancel();
          running.set(false);
          notice.set({ tone: "warning", text: "Run stopped." });
        }
      },
    },
    { when: "always" },
  );

  // The menu's own keys. They fire while the field has the keyboard focus, and
  // let the key go on afterwards so the caret still moves: a `/name` is one
  // line, so the caret has nowhere to go.
  keymap.bind(
    {
      up: () => {
        if (slashMatches().length > 0) {
          moveSlash(-1);
          return;
        }
        if (treeOpen()) treeSelected.set(Math.max(0, treeSelected() - 1));
      },
      down: () => {
        if (slashMatches().length > 0) {
          moveSlash(1);
          return;
        }
        if (treeOpen()) {
          treeSelected.set(Math.min(treeLines().length - 1, treeSelected() + 1));
        }
      },
      tab: () => {
        const matches = slashMatches();
        if (matches.length === 0) return;
        const command = matches[Math.min(slashHighlight(), matches.length - 1)];
        if (command) draft.set(completion(command));
      },
    },
    { when: "always", passThrough: true },
  );

  const status = (): ChatStatus => (running() ? "busy" : "ready");
  const pageTitle = () =>
    page() === "settings" ? "Settings" : page() === "search" ? "Search" : undefined;

  const openSettings = () => {
    page.set("settings");
  };
  const closePage = () => {
    page.set("chat");
  };

  // The composer's props, computed again when what they read changes: the view
  // below hands each of them on as an attribute, and an attribute expression
  // reads its value again only when what it names changes.
  const composerProps = computed(() => ({
            text: draft(),
            placeholder: "Describe a task. Enter sends it, Shift+Enter adds a line.",
            // The tree takes the keyboard while it is open, so its own
            // keys are not read as typing.
            focused: !treeOpen(),
            ready: true,
            running: running(),
            pending: false,
            model: modelName(),
            modelId: modelId(),
            thinking: thinking(),
            thinkingLevels: thinkingLevels(),
            thinkingValue: thinkingValue(),
            thinkingOpen: thinkingOpen(),
            onToggleThinking: () => thinkingOpen.set(!thinkingOpen()),
            onPickThinking: (value: string) => {
      const session = live.current;
      if (!session) return;
      thinkingOpen.set(false);
      if (!session.setReasoning(value)) {
      notice.set({ tone: "error", text: "Could not change the thinking level." });
      return;
      }
      readChips(session);
            },
            usage: usage(),
            usageDetail: usageDetail(),
            usageOpen: usageOpen(),
            onToggleUsage: () => usageOpen.set(!usageOpen()),
            models: models(),
            pluginCommands: pluginCatalog()
      .commands.filter((command) => command.inComposer)
      .map((command) => ({
      id: command.id,
      title: command.title,
      icon: command.icon,
      active: false,
      })),
            onRunPluginCommand: (id: string) => {
      runPluginCommand(id);
            },
            pickerOpen: pickerOpen(),
            onTogglePicker: () => pickerOpen.set(!pickerOpen()),
            onPickModel: (id: string) => {
      pickerOpen.set(false);
      const session = live.current;
      // No session yet: the choice is what the first one starts on.
      if (!session) {
      modelId.set(id);
      modelName.set(modelNameOf(id));
      return;
      }
      const level = session.setModel(id);
      if (!level) {
      notice.set({ tone: "error", text: `Could not switch to ${id}.` });
      return;
      }
      readChips(session);
            },
            canCompact: rows().length > 0,
            compacting: false,
            slashCommands: slashMatches(),
            slashHighlight: slashHighlight(),
            onPickSlash: acceptSlash,
            onChangeText: (text: string) => {
      draft.set(text);
      slashHighlight.set(0);
            },
            onSubmit: submitDraft,
            onStop: () => {
      live.current?.cancel();
      running.set(false);
            },
            onAskAgain: () => {
      rows.set([
      ...rows(),
      {
        kind: "notice",
        tone: "info",
        text: "Approvals are asked for again.",
      } as ChatRow,
      ]);
            },
            onCompact: () => {
              live.current?.compact();
              // The summary rewrites the transcript, so it is read again.
              startPolling();
            },
            onFieldRef: (node: unknown) => {
              field.node = node as { focus: () => void; blur: () => void } | undefined;
            },
            onPaste: (event: PasteEvent) => {
              void attachPasted(event, {
                add: (attachment: Attachment) =>
                  attached.update((list) => [...list, attachment]),
                tell: (text: string) => notice.set({ tone: "info", text }),
              });
            },
            attachments: attached(),
            onRemoveAttachment: (path: string) =>
              attached.update((list) => list.filter((attachment) => attachment.path !== path)),
  }));

  // While the tree is open it takes the keys, so the message field gives them
  // up; closing it puts the field back where the user was typing. A focused
  // field keeps the arrows and Return for itself, as an editor does.
  effect(() => {
    if (treeOpen()) field.node?.blur();
    else field.node?.focus();
  });

  return (
    <View
      style={{
        flex: 1,
        width: "100%",
        height: "100%",
        backgroundColor: colors.editorBackground,
      }}
    >
      <TitleBar
        colors={colors}
        active
        crumb={
          activeSession()
            ? { workspace: workspaces()[0]?.name ?? "", title: activeSession() ?? "" }
            : undefined
        }
        pageTitle={pageTitle()}
        status={page() === "chat" && activeSession() ? status() : undefined}
        leftDockShown={leftDock()}
        rightDockShown={rightDock()}
        detailsExpanded={detailsExpanded()}
        hasSessions={tabs().length > 0}
        update={titleUpdate()}
        onRestartToUpdate={restartToUpdate}
        onToggleLeftDock={() => leftDock.set(!leftDock())}
        onToggleRightDock={() => rightDock.set(!rightDock())}
        onToggleDetails={() => detailsExpanded.set(!detailsExpanded())}
        onOpenSettings={openSettings}
        onReloadSessions={() => workspaces.set(loadWorkspaces())}
      />

      {/* The docks sit beside the main column, as in the hub: a row, the left
          dock, the column, the right dock. */}
      <View
        style={{
          flex: 1,
          width: "100%",
          minHeight: 0,
          flexDirection: "row",
          position: "relative",
        }}
      >
        {leftDock() ? (
          <Dock
            colors={colors}
            side="left"
            width={LEFT_DOCK_WIDTH}
            panels={["sessions"]}
            active={leftPanel()}
            onShowPanel={(kind) => leftPanel.set(kind)}
            onSearchSessions={() => page.set("search")}
            onAddWorkspace={addWorkspace}
          >
            <SessionsPanel
              colors={colors}
              workspaces={workspaces()}
              activeId={activeSession()}
              showHidden={{}}
              onToggleWorkspace={(path) => {
                workspaces.set(
                  workspaces().map((entry) =>
                    entry.path === path ? { ...entry, expanded: !entry.expanded } : entry,
                  ),
                );
              }}
              onNewSession={newSession}
              onRemoveWorkspace={(path) => {
                workspaces.set(workspaces().filter((entry) => entry.path !== path));
              }}
              onOpenSession={(id) => {
                activeSession.set(id);
                page.set("chat");
                rows.set(readTranscript(id));
                const workspace = workspaces().find((entry) =>
                  entry.sessions.some((session) => session.id === id),
                )?.path;
                if (workspace) loadDock(workspace);
              }}
              renaming={renaming()}
              renameDraft={renameDraft()}
              onStartRename={(id) => {
                renaming.set(id);
                renameDraft.set(
                  workspaces()
                    .flatMap((entry) => entry.sessions)
                    .find((session) => session.id === id)?.title ?? "",
                );
              }}
              onRenameDraft={(text) => renameDraft.set(text)}
              onCommitRename={() => {
                const id = renaming();
                const name = renameDraft().trim();
                if (!id || name.length === 0) {
                  renaming.set(undefined);
                  return;
                }
                const next = { ...names(), [id]: name };
                names.set(next);
                Storage.setItem("session-names", JSON.stringify(next)).catch(() => {
                  // Storage refused; the name still holds for this run.
                });
                workspaces.set(
                  workspaces().map((entry) => ({
                    ...entry,
                    sessions: entry.sessions.map((session) =>
                      session.id === id ? { ...session, title: name } : session,
                    ),
                  })),
                );
                renaming.set(undefined);
              }}
              onToggleHidden={(path) => {
                workspaces.set(
                  workspaces().map((entry) =>
                    entry.path === path
                      ? {
                          ...entry,
                          sessions: entry.sessions.map((session) => ({
                            ...session,
                            hidden: !session.hidden,
                          })),
                        }
                      : entry,
                  ),
                );
              }}
            />
          </Dock>
        ) : null}

        {/* The main column: the tab strip, then the page. */}
        <View
          style={{
            flex: 1,
            minWidth: 0,
            minHeight: 0,
            flexDirection: "column",
            // The session tree is drawn over it, as `src/chat.rs` draws it over
            // the transcript.
            position: "relative",
          }}
        >
          <TabBar
            colors={colors}
            tabs={tabs()}
            activeId={activeSession()}
            pageTitle={pageTitle()}
            onActivate={(id) => {
              activeSession.set(id);
              page.set("chat");
            }}
            onClose={(id) => {
              tabs.set(tabs().filter((tab) => tab.id !== id));
              if (activeSession() === id) activeSession.set(undefined);
            }}
            onCloseAll={() => {
              tabs.set([]);
              activeSession.set(undefined);
            }}
          />
          {notice() ? (
            <NoticeBar
              colors={colors}
              tone={notice()!.tone}
              text={notice()!.text}
              onDismiss={() => notice.set(undefined)}
            />
          ) : null}
          {page() === "settings" ? (
            <SettingsPage
              colors={colors}
              section={section()}
              state={settings()}
              update={update()}
              updatable={update().installed ?? false}
              onCheckForUpdates={checkForUpdates}
              onRestartToUpdate={restartToUpdate}
              onSelectSection={(next) => section.set(next)}
              onSetTheme={(theme) => {
                settings.set({ ...settings(), theme });
                Backend.setSetting("theme", JSON.stringify(theme));
              }}
              onStepAgentSize={(delta) => {
                const agentSize = Math.min(32, Math.max(8, settings().agentSize + delta));
                settings.set({ ...settings(), agentSize });
                Backend.setSetting("agent_font_size", String(agentSize));
              }}
              onStepCodeSize={(delta) => {
                const codeSize = Math.min(32, Math.max(8, settings().codeSize + delta));
                settings.set({ ...settings(), codeSize });
                Backend.setSetting("buffer_font_size", String(codeSize));
              }}
              onOpenSettingsFile={() => Backend.openFile(settings().settingsPath)}
              onPluginValue={writePluginValue}
              onRunPluginCommand={runPluginCommand}
              onOpenPluginsFolder={() =>
                Backend.openFolder(`${settings().dataDirectory}/plugins`)
              }
              onExtensionAction={(action, id) => {
                const result = Backend.extensionAction(action, id);
                const next = readExtensions();
                extensions.set(next);
                settings.set({
                  ...settings(),
                  installedExtensions: next.installed,
                  officialExtensions: next.official,
                });
                notice.set({
                  tone: result.includes("failed") ? "error" : "info",
                  text: result,
                });
              }}
              onClose={closePage}
            />
          ) : activeSession() === undefined ? (
            <Placeholder
              colors={colors}
              noWorkspaces={workspaces().length === 0}
              onAddWorkspace={addWorkspace}
            />
          ) : (
            <ChatView
              colors={colors}
              font={settings().codeFont}
              rows={rows()}
              loadingHistory={false}
              backend="octet"
              wide={false}
              sessionId={activeSession()}
              onOpenLink={(link) => {
                if (link.state.kind !== "session") {
                  notice.set({
                    tone: "warning",
                    text: link.state.kind === "unavailable" ? link.state.long : "Still checking.",
                  });
                  return;
                }
                activeSession.set(link.file);
                page.set("chat");
                rows.set(readTranscript(link.file));
                const workspace = link.state.workspace;
                if (workspace) loadDock(workspace);
              }}
              onAnswerApproval={(id, approved) => {
                live.current?.respond(id, approved);
                rows.set(
                  rows().map((row) =>
                    row.kind === "approval" && row.id === id
                      ? { ...row, answered: approved }
                      : row,
                  ),
                );
              }}
              onToggleRow={(index) => {
                const next = rows().slice();
                const row = next[index];
                if (row && row.kind === "tool") {
                  next[index] = { ...row, expanded: !row.expanded };
                  rows.set(next);
                }
              }}
              composer={composerProps()}
            />
          )}
          {treeOpen() ? (
            <View
              style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0 }}
            >
              <TreeShortcuts
                onGo={() => moveInTree(false)}
                onGoSummary={() => moveInTree(true)}
                onFork={forkInTree}
              />
              <SessionTree
                colors={colors}
                lines={treeLines()}
                selected={treeSelected()}
                loading={false}
                onSelect={(index) => treeSelected.set(index)}
                onClose={() => treeOpen.set(false)}
              />
            </View>
          ) : null}
        </View>

        {rightDock() ? (
          <Dock
            colors={colors}
            side="right"
            width={RIGHT_DOCK_WIDTH}
            panels={["files", "diff"]}
            active={rightPanel()}
            onShowPanel={(kind) => rightPanel.set(kind)}
          >
            {rightPanel() === "files" ? (
              <FilesPanel
                colors={colors}
                entries={files()}
                refreshing={false}
                onOpen={(path) => {
                  const entry = files().find((file) => file.path === path);
                  if (!entry) return;
                  if (!entry.isDir) {
                    Backend.openFile(path);
                    return;
                  }
                  let children: FileEntry[] = [];
                  try {
                    children = JSON.parse(Backend.directory(path, dockWorkspace()));
                  } catch {
                    children = [];
                  }
                  const rest = files().filter((file) => !file.path.startsWith(`${path}/`));
                  files.set([
                    ...rest.map((file) =>
                      file.path === path ? { ...file, expanded: !file.expanded } : file,
                    ),
                    ...(entry.expanded
                      ? []
                      : children.map((child) => ({
                          ...child,
                          depth: entry.depth + 1,
                          expanded: false,
                        }))),
                  ]);
                }}
              />
            ) : (
              <DiffPanel
                colors={colors}
                files={diffs()}
                expanded={expandedDiffs()}
                font={settings().codeFont}
                loading={false}
                onToggleFile={(path) =>
                  expandedDiffs.set({
                    ...expandedDiffs(),
                    [path]: !expandedDiffs()[path],
                  })
                }
              />
            )}
          </Dock>
        ) : null}
      </View>
    </View>
  );
}

mount(() => (
  <Window id="main" title="Pi GPUI">
    <App />
  </Window>
));
