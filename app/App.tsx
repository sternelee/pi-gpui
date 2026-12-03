// Pi GPUI, in TSX. The layout is the desktop app's: a title bar, a left dock of
// sessions, the open session or page, a right dock of files and changes. The
// backend is Rust (`ext/pi-gpui-native`, over `crates/pi-core`), the same code
// the gpui build links.

import { ErrorBoundary, mount, signal, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Backend } from "pi-gpui-native";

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
  const leftDock = signal(false);
  const rightDock = signal(false);
  const leftPanel = signal<PanelKind>("sessions");
  const rightPanel = signal<PanelKind>("files");

  // The transcript and the field.
  const rows = signal<ChatRow[]>([]);
  const draft = signal("");
  const running = signal(false);
  const detailsExpanded = signal(true);

  // The sidebar: the workspaces octet has sessions for, and their sessions.
  // Both come from Rust, which reads the same files the desktop app does.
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

  // The right dock's contents.
  const files = signal<FileEntry[]>([]);
  const diffs = signal<FileDiff[]>([]);
  const expandedDiffs = signal<Record<string, boolean>>({});

  // Search.
  const searchQuery = signal("");
  const searchHits = signal<SearchHit[]>([]);

  // The open tabs, in order.
  const tabs = signal<Tab[]>([]);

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
        onReloadSessions={() => {}}
      />

      <View style={{ flex: 1, minHeight: 0, position: "relative" }}>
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
            onAddWorkspace={() => {}}
          >
            <SessionsPanel
              colors={colors}
              workspaces={workspaces()}
              activeId={activeSession()}
              showHidden={{}}
              onToggleWorkspace={() => {}}
              onNewSession={() => {}}
              onRemoveWorkspace={() => {}}
              onOpenSession={(id) => {
                activeSession.set(id);
                page.set("chat");
              }}
              onToggleHidden={() => {}}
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
              onOpenSettingsFile={() => {}}
              onClose={closePage}
            />
          ) : activeSession() === undefined ? (
            <Placeholder
              colors={colors}
              noWorkspaces={workspaces().length === 0}
              onAddWorkspace={() => {}}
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
              onToggleRow={() => {}}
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
                  rows.set([...rows(), { kind: "user", text, steering: running() }]);
                  draft.set("");
                },
                onStop: () => running.set(false),
                onAskAgain: () => {},
                onCompact: () => {},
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
                onOpen={() => {}}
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
