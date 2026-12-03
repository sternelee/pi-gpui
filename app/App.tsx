// Pi GPUI, in TSX. The layout is the desktop app's: a title bar, a left dock of
// sessions, the open session or page, a right dock of files and changes. The
// backend is Rust (`ext/pi-gpui-native`, over `crates/pi-core`), the same code
// the gpui build links.

import { ErrorBoundary, mount, Picker, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Backend, Session } from "pi-gpui-native";

import { AYU_DARK, AYU_LIGHT, type ThemeColors } from "./src/lib/theme";
import { TitleBar, type ChatStatus } from "./src/views/TitleBar";
import { TabBar, type Tab } from "./src/views/TabBar";
import { Dock, type PanelKind } from "./src/views/Dock";
import { SessionsPanel, type WorkspaceEntry } from "./src/views/SessionsPanel";
import { FilesPanel, type FileEntry } from "./src/views/FilesPanel";
import { DiffPanel, type FileDiff } from "./src/views/DiffPanel";
import { ChatView } from "./src/views/ChatView";
import { Placeholder } from "./src/views/Placeholder";
import { SettingsPage, type SettingsSection, type SettingsState } from "./src/views/SettingsPage";
import { SearchPage, type SearchHit } from "./src/views/SearchPage";
import type { ChatRow } from "./src/views/ChatRows";

/** What the main column shows. */
type Page = "chat" | "settings" | "search";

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

function App() {
  // The theme follows the system unless the settings say otherwise.
  const dark = signal(true);
  const colors: ThemeColors = dark() ? AYU_DARK : AYU_LIGHT;

  // What the main column shows, and the settings page's own state.
  const page = signal<Page>("settings");
  const section = signal<SettingsSection>("Appearance");
  // Read once from Rust: the settings file, and where things live.
  const stored = JSON.parse(Backend.settings()) as {
    theme: string;
    uiFont: string;
    agentSize: number;
    codeFont: string;
    codeSize: number;
  };
  const settings = signal<SettingsState>({
    theme: stored.theme,
    uiFont: stored.uiFont,
    agentSize: stored.agentSize,
    codeFont: stored.codeFont,
    codeSize: stored.codeSize,
    settingsPath: Backend.settingsPath(),
    dataDirectory: Backend.dataDirectory(),
    appVersion: "0.2.17",
    octetVersion: Backend.octetVersion(),
    pluginCount: 0,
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

  // The right dock's contents, read from the workspace when a session opens.
  const files = signal<FileEntry[]>([]);
  const diffs = signal<FileDiff[]>([]);
  const expandedDiffs = signal<Record<string, boolean>>({});

  const loadDock = (workspace: string) => {
    if (!workspace) return;
    let entries: { name: string; isDir: boolean }[] = [];
    try {
      entries = JSON.parse(Backend.directory(workspace));
    } catch {
      entries = [];
    }
    files.set(
      entries.map((entry) => ({
        path: `${workspace}/${entry.name}`,
        name: entry.name,
        isDir: entry.isDir,
        depth: 0,
        expanded: false,
      })),
    );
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

  // Drains the live session's events while a run is going. One timer, cleared
  // when the turn ends.
  const startPolling = () => {
    if (poll.handle) return;
    poll.handle = setInterval(() => {
      const session = live.current;
      if (!session) {
        clearInterval(poll.handle);
        poll.handle = 0;
        return;
      }
      let events: any[] = [];
      try {
        events = JSON.parse(session.drain());
      } catch {
        return;
      }
      if (events.length === 0) return;
      let next = rows();
      let finished = false;
      for (const event of events) {
        next = applyEvent(next, event);
        if (event.kind === "turn_finished" || event.kind === "failed") finished = true;
      }
      rows.set(next);
      if (finished) {
        running.set(false);
        clearInterval(poll.handle);
        poll.handle = 0;
      }
    }, 120) as unknown as number;
  };

  const status = (): ChatStatus => (running() ? "busy" : "ready");
  const pageTitle = () =>
    page() === "settings" ? "Settings" : page() === "search" ? "Search" : undefined;

  const openSettings = () => {
    page.set("settings");
  };
  const closePage = () => {
    page.set("chat");
  };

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
        onToggleLeftDock={() => leftDock.set(!leftDock())}
        onToggleRightDock={() => rightDock.set(!rightDock())}
        onToggleDetails={() => detailsExpanded.set(!detailsExpanded())}
        onOpenSettings={openSettings}
        onReloadSessions={() => workspaces.set(loadWorkspaces())}
      />

      <View style={{ flex: 1, width: "100%", minHeight: 0, position: "relative" }}>
        {leftDock() ? (
          <Dock
            colors={colors}
            side="left"
            floating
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
              onNewSession={(path) => {
                rows.set([]);
                page.set("chat");
                live.current = null;
                const session = new Session();
                const file = session.start(path, "", "");
                live.current = session;
                activeSession.set(file);
                tabs.set([
                  ...tabs(),
                  { id: file, workspace: path, title: "New session", status: "ready" },
                ]);
              }}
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
          {page() === "settings" ? (
            <SettingsPage
              colors={colors}
              section={section()}
              state={settings()}
              onSelectSection={(next) => section.set(next)}
              onSetTheme={(theme) => settings.set({ ...settings(), theme })}
              onStepAgentSize={(delta) =>
                settings.set({
                  ...settings(),
                  agentSize: Math.min(32, Math.max(8, settings().agentSize + delta)),
                })
              }
              onStepCodeSize={(delta) =>
                settings.set({
                  ...settings(),
                  codeSize: Math.min(32, Math.max(8, settings().codeSize + delta)),
                })
              }
              onOpenSettingsFile={() => Backend.openFile(settings().settingsPath)}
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
              onToggleRow={(index) => {
                const next = rows().slice();
                const row = next[index];
                if (row && row.kind === "tool") {
                  next[index] = { ...row, expanded: !row.expanded };
                  rows.set(next);
                }
              }}
              composer={{
                text: draft(),
                placeholder: "Describe a task. Enter sends it, Shift+Enter adds a line.",
                focused: true,
                ready: true,
                running: running(),
                pending: false,
                model: "octet",
                usage: 0,
                canCompact: rows().length > 0,
                compacting: false,
                onChangeText: (text) => draft.set(text),
                onSubmit: () => {
                  const text = draft().trim();
                  if (text.length === 0) return;
                  const steering = running();
                  if (!live.current) {
                    const workspace = workspaces()[0]?.path ?? "";
                    if (!workspace) return;
                    const session = new Session();
                    session.start(workspace, activeSession() ?? "", "");
                    live.current = session;
                  }
                  if (!live.current.prompt(text, steering)) return;
                  rows.set([...rows(), { kind: "user", text, steering } as ChatRow]);
                  draft.set("");
                  running.set(true);
                  startPolling();
                },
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
                },
              }}
            />
          )}
        </View>

        {rightDock() ? (
          <Dock
            colors={colors}
            side="right"
            floating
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
                  let children: { name: string; isDir: boolean }[] = [];
                  try {
                    children = JSON.parse(Backend.directory(path));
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
                          path: `${path}/${child.name}`,
                          name: child.name,
                          isDir: child.isDir,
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
