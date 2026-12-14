//! Root view: side panels (projects and sessions, files, changes)
//! around the active chat.
//!
//! Every opened session owns its own pi process. Switching between them never
//! stops work; closing the app closes stdin of each process.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyBinding, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, SharedString, StyleRefinement, Subscription, Task, Window, WindowControlArea,
    actions, anchored, deferred, div, point, px,
};
use serde_json::{Value, json};

use crate::chat::{ChatEvent, ChatStatus, ChatView, DetailsExpanded};
use crate::diff::DiffPanel;
use crate::dock::{DockSide, Docks, PanelKind};
use crate::file_tree::{FilesEvent, FilesPanel};
use crate::platform;
use crate::plugins::{
    CommandContext, PluginEvent, PluginRegistry, PluginReply, PluginRequest, PluginSetting,
    RunPluginCommand, SettingKind,
};
use crate::sessions::{self, SessionSummary};
use crate::settings::{self, Settings};
use crate::text_input::TextInput;
use crate::ui::AnimationTicker;
use crate::ui::prelude::*;
use crate::updater::{AutoUpdater, UpdateStatus};

actions!(
    hub,
    [
        AddWorkspace,
        NewChat,
        CloseChat,
        ToggleDetails,
        CancelRename,
        OpenSettings,
        Minimize,
        Zoom,
        ToggleFullScreen,
        ToggleLeftDock,
        ToggleRightDock,
        ToggleFiles,
        ToggleChanges,
        ReloadSessions,
        SearchSessions,
        CloseSessionSearch,
        ToggleSearchCase,
        ToggleSearchWord,
        ToggleSearchRegex
    ]
);

mod search;

/// ⌘1…⌘9: the n-th open session tab (1-based).
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = hub, no_json)]
pub struct SelectSession {
    pub index: usize,
}

const KEY_CONTEXT: &str = "Hub";
const RENAME_CONTEXT: &str = "SessionRename";
const SETTINGS_FIELD_CONTEXT: &str = "SettingsField";
/// Height of the strip of open session tabs above the chat.
const TAB_BAR_HEIGHT: f32 = 34.;
const SESSIONS_PER_WORKSPACE: usize = 20;
/// How long the first sessions wait for plugin manifests to be read.
const PLUGIN_LOAD_PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);
/// Our own title bar replaces the native one (see `main.rs`). The traffic
/// lights are placed at (12, 11) so they sit centered in this height.
pub const TITLE_BAR_HEIGHT: f32 = 38.;
/// Room for the macOS traffic lights, as in Zed's `TRAFFIC_LIGHT_PADDING`.
const TRAFFIC_LIGHT_PADDING: f32 = 84.;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        crate::keys::key_binding("cmd-o", AddWorkspace, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-n", NewChat, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-w", CloseChat, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-shift-e", ToggleDetails, Some(KEY_CONTEXT), cx),
        KeyBinding::new("escape", CancelRename, Some(RENAME_CONTEXT)),
        crate::keys::key_binding("cmd-,", OpenSettings, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-b", ToggleLeftDock, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-r", ToggleRightDock, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-shift-r", ReloadSessions, Some(KEY_CONTEXT), cx),
        crate::keys::key_binding("cmd-shift-f", SearchSessions, Some(KEY_CONTEXT), cx),
        KeyBinding::new("escape", CloseSessionSearch, Some(search::SEARCH_CONTEXT)),
        crate::keys::key_binding(
            "alt-cmd-c",
            ToggleSearchCase,
            Some(search::SEARCH_CONTEXT),
            cx,
        ),
        crate::keys::key_binding(
            "alt-cmd-w",
            ToggleSearchWord,
            Some(search::SEARCH_CONTEXT),
            cx,
        ),
        crate::keys::key_binding(
            "alt-cmd-x",
            ToggleSearchRegex,
            Some(search::SEARCH_CONTEXT),
            cx,
        ),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-m", Minimize, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, Some(KEY_CONTEXT)),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([KeyBinding::new("f11", ToggleFullScreen, Some(KEY_CONTEXT))]);
    let numbered: Vec<_> = (1..=9)
        .map(|index| {
            crate::keys::key_binding(
                &format!("cmd-{index}"),
                SelectSession { index },
                Some(KEY_CONTEXT),
                cx,
            )
        })
        .collect();
    cx.bind_keys(numbered);
}

/// What the status bar calls the agent.
fn agent_label() -> &'static str {
    "octet"
}

enum InstallationState {
    /// The startup moment before the first session opens; the agent is this
    /// binary, so there is nothing to look up or version-gate.
    Checking,
    Ready,
}

#[derive(PartialEq, Eq)]
enum SessionsState {
    NotLoaded,
    Loading,
    Loaded,
}

/// One session line in the sidebar.
#[derive(Clone)]
struct SessionRow {
    id: ElementId,
    title: String,
    open_chat: Option<Entity<ChatView>>,
    workspace: PathBuf,
    file: Option<PathBuf>,
    /// "3h" for listed sessions.
    age: Option<String>,
    hidden: bool,
}

struct SessionMenu {
    row: SessionRow,
    position: Point<Pixels>,
}

struct Renaming {
    row: SessionRow,
    input: Entity<TextInput>,
}

impl Renaming {
    fn matches(&self, row: &SessionRow) -> bool {
        match (&self.row.file, &row.file) {
            (Some(left), Some(right)) => left == right,
            _ => self.row.open_chat.is_some() && self.row.open_chat == row.open_chat,
        }
    }
}

/// Text fields of the open Settings page (the other controls need no state).
struct SettingsPage {
    /// The page scrolls; without a handle `overflow_y_scroll` never moves.
    scroll: gpui::ScrollHandle,
    /// The section the sidebar has selected; the page shows only that one.
    section: SettingsSection,
    ui_font: Entity<TextInput>,
    code_font: Entity<TextInput>,
    /// Text and number fields of plugin settings, by settings.json key.
    plugin_fields: std::collections::HashMap<String, Entity<TextInput>>,
    /// octet's extension bundles: what the last read found, and the output of
    /// the last install, update or removal.
    extensions: ExtensionsPage,
    /// The language dropdown is open.
    language_open: bool,
    /// When it last closed: the click that closed it arrives right after.
    language_closed_at: Option<Instant>,
}

/// The parts of the settings page, one per sidebar entry. The order here is
/// the order of the sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsSection {
    #[default]
    Appearance,
    Fonts,
    Plugins,
    Extensions,
    About,
}

impl SettingsSection {
    /// Every section, in sidebar order.
    const ALL: [SettingsSection; 5] = [
        SettingsSection::Appearance,
        SettingsSection::Fonts,
        SettingsSection::Plugins,
        SettingsSection::Extensions,
        SettingsSection::About,
    ];

    fn title(self) -> String {
        match self {
            SettingsSection::Appearance => t!("settings-appearance"),
            SettingsSection::Fonts => t!("settings-fonts"),
            SettingsSection::Plugins => t!("settings-plugins"),
            SettingsSection::Extensions => t!("settings-extensions"),
            SettingsSection::About => t!("settings-about-section"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            SettingsSection::Appearance => IconName::Eye,
            SettingsSection::Fonts => IconName::TextSize,
            SettingsSection::Plugins => IconName::Tool,
            SettingsSection::Extensions => IconName::Sparkle,
            SettingsSection::About => IconName::InfoCircle,
        }
    }

    /// One line under the section's heading, saying what lives there.
    fn description(self) -> String {
        match self {
            SettingsSection::Appearance => t!("settings-section-appearance-about"),
            SettingsSection::Fonts => t!("settings-section-fonts-about"),
            SettingsSection::Plugins => t!("settings-section-plugins-about"),
            SettingsSection::Extensions => t!("settings-section-extensions-about"),
            SettingsSection::About => t!("settings-section-about-about"),
        }
    }
}

/// A click that arrives this soon after the language list closed is the one
/// that closed it: it must not open it again.
const LANGUAGE_MENU_REOPEN_GUARD: Duration = Duration::from_millis(250);

/// How long the refresh button keeps spinning at least, so a click is answered
/// even when the read itself finishes before the next animation frame.
const MIN_READ_SPIN: Duration = Duration::from_millis(400);

/// The octet bundle that runs pi extensions. The Pi extensions field only
/// means something once it is installed: without it nothing loads them.
const PI_COMPAT_BUNDLE: &str = "octet-pi-compat";

/// The extension section of the settings page.
#[derive(Default)]
struct ExtensionsPage {
    /// `None` until the first read finishes.
    installed: Option<Vec<crate::octet::extensions::Installed>>,
    /// The action in flight, for the spinner and to refuse a second one.
    running: Option<crate::octet::extensions::Action>,
    /// Kept apart from `running`: a read is not an action, it changes nothing
    /// on disk, so it needs neither the output pane nor the busy row.
    reading: bool,
    /// The read whose answer counts. A read that finishes after a newer one
    /// has started is dropped instead of overwriting the newer list.
    read_seq: u64,
    /// The last finished action's output, and what it was. The label is a
    /// sentence, not an `Action`: pi extensions have actions of their own.
    last: Option<(SharedString, crate::octet::extensions::Output)>,
    /// The pi packages pi's settings list, read with the bundles.
    pi_installed: Option<Vec<crate::octet::pi_extensions::Entry>>,
    /// Whether pi is on this machine. Probed with the list, in the background:
    /// the lookup can start a login shell, which must not run in a render.
    pi_available: bool,
    /// The source typed into the Pi extensions field.
    pi_input: Option<Entity<TextInput>>,
    /// The pi action in flight, for its busy row and to refuse a second one.
    pi_running: Option<SharedString>,
    /// The last pi action's output, shown inside the Pi group: its result
    /// belongs next to its field, not at the bottom of the bundle catalog.
    pi_last: Option<(SharedString, crate::octet::extensions::Output)>,
    /// The pi output pane scrolls on its own.
    pi_output_scroll: gpui::ScrollHandle,
    /// The archive chosen for `--path`.
    archive: Option<PathBuf>,
    /// The task of an in-flight action, so closing the page does not orphan it.
    task: Option<Task<()>>,
    /// The output pane scrolls on its own.
    output_scroll: gpui::ScrollHandle,
}

struct OpenChat {
    view: Entity<ChatView>,
    _subscription: Subscription,
}

/// A project being dragged in the sidebar to reorder it; also its drag preview.
#[derive(Clone)]
struct DraggedWorkspace {
    path: PathBuf,
    name: SharedString,
    index: usize,
}

impl Render for DraggedWorkspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        h_flex()
            .gap(px(6.))
            .h(px(26.))
            .px(px(8.))
            .rounded(px(5.))
            .bg(colors.elevated_surface_background)
            .border_1()
            .border_color(colors.border)
            .shadow_md()
            .child(
                Icon::new(IconName::Folder)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Label::new(self.name.clone())
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM),
            )
    }
}

/// A session tab being dragged to reorder it; also its drag preview.
#[derive(Clone)]
struct DraggedTab {
    id: gpui::EntityId,
    title: SharedString,
    index: usize,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        h_flex()
            .h(px(26.))
            .max_w(px(220.))
            .px(px(10.))
            .rounded(px(5.))
            .bg(colors.elevated_surface_background)
            .border_1()
            .border_color(colors.border)
            .shadow_md()
            .child(
                Label::new(self.title.clone())
                    .size(LabelSize::Small)
                    .truncate(),
            )
    }
}

struct WorkspaceEntry {
    path: PathBuf,
    name: SharedString,
    expanded: bool,
    sessions: Vec<SessionSummary>,
    sessions_state: SessionsState,
    /// A listing is in flight; the previous list stays visible meanwhile.
    refreshing: bool,
    chats: Vec<OpenChat>,
    _load_task: Task<()>,
}

impl WorkspaceEntry {
    fn new(path: PathBuf, expanded: bool) -> Self {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            path,
            name: name.into(),
            expanded,
            sessions: Vec::new(),
            sessions_state: SessionsState::NotLoaded,
            refreshing: false,
            chats: Vec::new(),
            _load_task: Task::ready(()),
        }
    }

    fn has_running_chat(&self, cx: &App) -> bool {
        self.chats
            .iter()
            .any(|chat| chat.view.read(cx).is_running())
    }
}

pub struct HubView {
    workspaces: Vec<WorkspaceEntry>,
    active_chat: Option<Entity<ChatView>>,
    installation: InstallationState,
    /// Message bar above the main area; the color picks its style.
    notice: Option<(String, Color)>,
    /// Session whose lease check is in flight; its row shows a spinner.
    opening_session: Option<PathBuf>,
    state_path: Option<PathBuf>,
    /// Workspace from the command line or an open link, and the session to
    /// open in it (a new one when absent), started once pi is verified.
    pending_open: Option<(PathBuf, Option<PathBuf>)>,
    focus_active_chat: bool,
    /// Mouse went down in the title bar; the next move starts a window drag.
    title_bar_drag_pending: bool,
    /// Hidden from the sidebar by the user (app state, pi's files untouched).
    hidden_sessions: HashSet<PathBuf>,
    /// Names the user gave sessions that have no name of their own in the
    /// store. octet records none, so the app keeps them here, keyed by file.
    session_names: HashMap<PathBuf, String>,
    /// Workspaces whose hidden sessions are shown for now.
    show_hidden: HashSet<PathBuf>,
    session_menu: Option<SessionMenu>,
    /// Linux has no menu bar: Settings, updates and Quit live in this menu,
    /// opened from the title bar. Holds where it opens.
    app_menu: Option<Point<Pixels>>,
    renaming: Option<Renaming>,
    /// Sessions being renamed through a short-lived pi process.
    renaming_sessions: HashSet<PathBuf>,
    /// ⌘ is held: the tabs show ⌘1…⌘9.
    command_held: bool,
    /// The Settings page replaces the main area while open.
    settings_page: Option<SettingsPage>,
    /// Session search (⌘⇧F); kept when hidden, so it comes back as it was.
    search: Option<search::SearchPage>,
    /// The search page replaces the main area.
    search_open: bool,
    /// A session opened from search: scroll to this line once it is shown.
    pending_reveal: Option<(PathBuf, String)>,
    docks: Docks,
    diff_panel: Entity<DiffPanel>,
    files_panel: Entity<FilesPanel>,
    /// Right-click menu of a side panel.
    panel_menu: Option<PanelMenu>,
    /// A dock edge is being dragged.
    resizing_dock: Option<DockSide>,
    /// The chat the panels last followed; they catch up in the next render.
    panels_follow: Option<gpui::EntityId>,
    /// Tab order set by dragging; open sessions missing here go last.
    tab_order: Vec<gpui::EntityId>,

    focus_handle: FocusHandle,
    plugins: Entity<PluginRegistry>,
    _plugin_subscriptions: Vec<Subscription>,
    _check_task: Task<()>,
    _prompt_task: Task<()>,
    _open_task: Task<()>,
    /// Checking pi before every open session gets a fresh pi.
    reloading_sessions: bool,
    _reload_task: Task<()>,
    _save_task: Task<()>,
    animation: AnimationTicker,
}

impl HubView {
    pub fn new(
        initial_workspace: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // "theme": "system" follows the system light and dark mode.
        cx.observe_window_appearance(window, |_, window, cx| {
            settings::apply_theme_for(window.appearance(), cx)
        })
        .detach();
        // The page shows the current values; refresh fields not being edited.
        cx.observe_global::<Settings>(|this: &mut Self, cx| {
            if let Some(page) = &this.settings_page {
                let settings = Settings::get(cx).clone();
                for (key, input) in &page.plugin_fields {
                    let Some(setting) = this.plugins.read(cx).setting(key).cloned() else {
                        continue;
                    };
                    let value = setting.text(&setting.value(&settings));
                    input.update(cx, |input, cx| {
                        if input.text() != value {
                            input.set_text(value, cx);
                        }
                    });
                }
                for (input, value) in [
                    (page.ui_font.clone(), settings.ui_font_family),
                    (page.code_font.clone(), settings.buffer_font_family),
                ] {
                    input.update(cx, |input, cx| {
                        if input.text() != value {
                            input.set_text(value, cx);
                        }
                    });
                }
            }
            cx.notify();
        })
        .detach();
        let state_path = state_file_path();
        let expanded = state_path.as_deref().is_some_and(load_expand_details);
        cx.set_global(DetailsExpanded { expanded });
        let plugins = cx.new(|cx| PluginRegistry::new(KEY_CONTEXT, cx));
        let plugin_subscriptions = vec![
            cx.subscribe(&plugins, Self::on_plugin_event),
            // Plugin statuses live in the title bar.
            cx.observe(&plugins, |this, _, cx| {
                // Plugins load after the window opens; their fields may be new.
                this.ensure_plugin_fields(cx);
                cx.notify();
            }),
            // The update chip lives in the title bar; manual checks report here.
            cx.observe(&AutoUpdater::global(cx), |this, updater, cx| {
                let result = updater.update(cx, |updater, _| updater.take_manual_result());
                if let Some(result) = result {
                    let current = updater.read(cx).current_version();
                    this.notice = match result {
                        UpdateStatus::UpToDate | UpdateStatus::Idle => Some((
                            t!("hub-up-to-date", version = current),
                            Color::Default,
                        )),
                        UpdateStatus::Ready(version) => Some((
                            t!("hub-update-ready", version = version),
                            Color::Default,
                        )),
                        UpdateStatus::Failed(error) => {
                            Some((t!("hub-update-failed", error = error), Color::Warning))
                        }
                        UpdateStatus::Checking | UpdateStatus::Downloading(_) => None,
                    };
                }
                cx.notify();
            }),
        ];
        let docks = state_path.as_deref().map(load_docks).unwrap_or_default();
        let diff_panel = cx.new(|_| DiffPanel::new());
        let files_panel = cx.new(FilesPanel::new);
        cx.subscribe(
            &files_panel,
            |this: &mut Self, _, event: &FilesEvent, cx| {
                let FilesEvent::InsertPath(path) = event;
                if let Some(chat) = &this.active_chat {
                    let edit = PluginEvent::ComposerInsert {
                        text: format!("{path} "),
                        replace_last: false,
                        space_before: true,
                    };
                    chat.update(cx, |chat, cx| chat.apply_plugin_edit(&edit, cx));
                    this.focus_active_chat = true;
                    cx.notify();
                }
            },
        )
        .detach();
        // Changes made in an editor show up when coming back to the app.
        cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                this.refresh_visible_panels(cx);
            }
        })
        .detach();
        let mut this = Self {
            workspaces: Vec::new(),
            active_chat: None,
            installation: InstallationState::Checking,
            notice: None,
            opening_session: None,
            state_path,
            pending_open: None,
            focus_active_chat: false,
            title_bar_drag_pending: false,
            hidden_sessions: HashSet::new(),
            session_names: HashMap::new(),
            show_hidden: HashSet::new(),
            session_menu: None,
            app_menu: None,
            renaming: None,
            renaming_sessions: HashSet::new(),
            command_held: false,
            settings_page: None,
            search: None,
            search_open: false,
            pending_reveal: None,
            docks,
            diff_panel,
            files_panel,
            panel_menu: None,
            resizing_dock: None,
            panels_follow: None,
            tab_order: Vec::new(),

            focus_handle: cx.focus_handle(),
            plugins,
            _plugin_subscriptions: plugin_subscriptions,
            _check_task: Task::ready(()),
            _prompt_task: Task::ready(()),
            _open_task: Task::ready(()),
            reloading_sessions: false,
            _reload_task: Task::ready(()),
            _save_task: Task::ready(()),
            animation: AnimationTicker::default(),
        };

        // The state file is tiny; reading it before the first frame avoids an
        // empty flash. Project folders are not touched here: they may need a
        // macOS permission prompt, which must not block startup.
        for (path, expanded) in this
            .state_path
            .as_deref()
            .map(load_state)
            .unwrap_or_default()
        {
            this.workspaces.push(WorkspaceEntry::new(path, expanded));
        }
        this.hidden_sessions = this
            .state_path
            .as_deref()
            .map(load_hidden_sessions)
            .unwrap_or_default();
        this.session_names = this
            .state_path
            .as_deref()
            .map(load_session_names)
            .unwrap_or_default();
        if let Some(path) = initial_workspace {
            this.add_workspace(path.clone(), cx);
            this.pending_open = Some((path, None));
            this.save(cx);
        }
        this.publish_projects(cx);
        let expanded: Vec<PathBuf> = this
            .workspaces
            .iter()
            .filter(|entry| entry.expanded)
            .map(|entry| entry.path.clone())
            .collect();
        for path in expanded {
            this.load_sessions(&path, cx);
        }
        this.check_installation(cx);
        let updated_from =
            AutoUpdater::global(cx).update(cx, |updater, _| updater.take_updated_from());
        if let Some(previous) = updated_from {
            this.notice = Some((
                t!(
                    "hub-updated",
                    version = env!("CARGO_PKG_VERSION"),
                    previous = previous
                ),
                Color::Default,
            ));
        }
        this
    }

    fn restart_to_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let running = self
            .workspaces
            .iter()
            .filter(|entry| entry.has_running_chat(cx))
            .count();
        let updater = AutoUpdater::global(cx);
        if running == 0 {
            updater.update(cx, |updater, cx| updater.restart_to_update(cx));
            return;
        }
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &t!("hub-restart-question"),
            Some(&t!("hub-restart-about")),
            &[t!("hub-restart").as_str(), t!("hub-cancel").as_str()],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await.ok() == Some(0) {
                updater.update(cx, |updater, cx| updater.restart_to_update(cx));
            }
        })
        .detach();
    }

    fn open_chats(&self) -> Vec<Entity<ChatView>> {
        self.workspaces
            .iter()
            .flat_map(|entry| entry.chats.iter().map(|chat| chat.view.clone()))
            .collect()
    }

    /// ⌘⇧R: every open session gets a fresh pi, so updated pi, extensions,
    /// skills and settings take effect without reopening each one.
    fn reload_sessions(&mut self, _: &ReloadSessions, window: &mut Window, cx: &mut Context<Self>) {
        let chats = self.open_chats();
        if chats.is_empty() || self.reloading_sessions {
            return;
        }
        let running = chats
            .iter()
            .filter(|chat| chat.read(cx).is_running())
            .count();
        if running == 0 {
            self.restart_sessions(cx);
            return;
        }
        let question = match running {
            1 => "pi is working in a session. Reload anyway?".to_string(),
            count => format!("pi is working in {count} sessions. Reload anyway?"),
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &question,
            Some(&t!("hub-restart-about")),
            &[t!("hub-reload").as_str(), t!("hub-cancel").as_str()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await.ok() == Some(0) {
                this.update(cx, |this, cx| this.restart_sessions(cx)).ok();
            }
        })
        .detach();
    }

    /// Restarts each open session on the built-in agent, which rereads its
    /// transcript and picks up updated extensions, skills and settings.
    fn restart_sessions(&mut self, cx: &mut Context<Self>) {
        let chats = self.open_chats();
        for chat in &chats {
            chat.update(cx, |chat, cx| chat.restart(cx));
        }
        self.notice = Some((
            match chats.len() {
                1 => "Reloaded 1 session.".to_string(),
                count => format!("Reloaded {count} sessions."),
            },
            Color::Default,
        ));
        cx.notify();
    }

    fn toggle_details(&mut self, _: &ToggleDetails, _: &mut Window, cx: &mut Context<Self>) {
        let expanded = !cx.global::<DetailsExpanded>().expanded;
        cx.set_global(DetailsExpanded { expanded });
        self.save(cx);
        cx.notify();
    }

    fn on_plugin_event(
        &mut self,
        _: Entity<PluginRegistry>,
        event: &PluginEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            PluginEvent::Notify { message, color } => {
                self.notice = Some((message.clone(), *color));
                cx.notify();
            }
            PluginEvent::Request(request) => self.handle_plugin_request(request.clone(), cx),
            PluginEvent::ComposerInsert { .. } | PluginEvent::ComposerSetText(_) => {
                match &self.active_chat {
                    Some(chat) => chat.update(cx, |chat, cx| chat.apply_plugin_edit(event, cx)),
                    None => {
                        self.notice = Some((
                            t!("hub-plugin-needs-session")
                                .to_string(),
                            Color::Warning,
                        ));
                        cx.notify();
                    }
                }
            }
        }
    }

    fn run_plugin_command(
        &mut self,
        action: &RunPluginCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let context = match &self.active_chat {
            Some(chat) => {
                let chat = chat.read(cx);
                CommandContext {
                    workspace: Some(chat.workspace().to_path_buf()),
                    session: chat.session_file().map(Path::to_path_buf),
                }
            }
            None => CommandContext::default(),
        };
        self.plugins.update(cx, |registry, cx| {
            registry.run_command(&action.command, context, cx)
        });
    }

    fn check_installation(&mut self, cx: &mut Context<Self>) {
        // With octet there is nothing to find or version-gate: the agent is
        // this binary. Sessions still wait for the plugin folder to be read,
        // so their extensions are known when they open.
        self.installation = InstallationState::Ready;
        let plugins_loaded = self.plugins.read(cx).loaded();
        let patience = cx.background_executor().timer(PLUGIN_LOAD_PATIENCE);
        self._check_task = cx.spawn(async move |this, cx| {
            futures::future::select(Box::pin(plugins_loaded), Box::pin(patience)).await;
            this.update(cx, |this, cx| {
                match this.pending_open.take() {
                    Some((path, Some(session))) => this.open_session(&path, session, cx),
                    Some((path, None)) => this.start_chat(&path, None, cx),
                    None => {}
                }
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    fn entry_mut(&mut self, workspace: &Path) -> Option<&mut WorkspaceEntry> {
        self.workspaces
            .iter_mut()
            .find(|entry| entry.path == workspace)
    }

    /// Handles a `pi-gpui://open` link (see `open_url.rs`): adds the project
    /// and opens the session, or a new one when the link names none.
    pub fn open_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let request = crate::open_url::parse(url);
        let Some(workspace) = request
            .as_ref()
            .and_then(|request| PathBuf::from(&request.workspace).canonicalize().ok())
            .filter(|path| path.is_dir())
        else {
            self.notice = Some((
                t!("hub-link-no-project", url = url),
                Color::Warning,
            ));
            cx.notify();
            return;
        };
        let session = request
            .and_then(|request| request.session)
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        self.add_workspace(workspace.clone(), cx);
        self.save(cx);
        if matches!(self.installation, InstallationState::Checking) {
            self.pending_open = Some((workspace, session));
            cx.notify();
            return;
        }
        match session {
            Some(session) => self.open_session(&workspace, session, cx),
            None => self.start_chat(&workspace, None, cx),
        }
    }

    fn add_workspace(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(entry) = self.entry_mut(&path) {
            entry.expanded = true;
        } else {
            self.workspaces
                .push(WorkspaceEntry::new(path.clone(), true));
        }
        self.load_sessions(&path, cx);
    }

    fn prompt_add_workspace(&mut self, _: &AddWorkspace, _: &mut Window, cx: &mut Context<Self>) {
        // On macOS our own picker reuses one panel; gpui's builds a new one each
        // time and blocks the main thread while doing it.
        #[cfg(target_os = "macos")]
        let picker = platform::pick_folders(t!("hub-add"));
        #[cfg(not(target_os = "macos"))]
        let picker = {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: true,
                prompt: Some(t!("hub-add").into()),
            });
            async move {
                match paths.await {
                    Ok(Ok(paths)) => Ok(paths),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(_) => Ok(None),
                }
            }
        };
        self._prompt_task = cx.spawn(async move |this, cx| {
            let selection = picker.await;
            this.update(cx, |this, cx| {
                match selection {
                    Ok(Some(paths)) => {
                        for path in paths {
                            this.add_workspace(path, cx);
                        }
                        this.save(cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        this.notice = Some((
                            t!("hub-picker-failed", error = error),
                            Color::Warning,
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        });
    }

    fn remove_workspace(&mut self, workspace: &Path, cx: &mut Context<Self>) {
        let Some(index) = self
            .workspaces
            .iter()
            .position(|entry| entry.path == workspace)
        else {
            return;
        };
        if self.workspaces[index].has_running_chat(cx) {
            self.notice = Some((
                format!(
                    "Work is still running in \"{}\". Stop it before removing the project.",
                    self.workspaces[index].name
                ),
                Color::Warning,
            ));
            cx.notify();
            return;
        }
        // Dropping the chats closes their pi processes. Session files stay untouched.
        let removed = self.workspaces.remove(index);
        for chat in &removed.chats {
            let handle = chat.view.read(cx).handle().to_string();
            self.plugins
                .update(cx, |registry, cx| registry.session_closed(&handle, cx));
        }
        if let Some(active) = &self.active_chat
            && removed.chats.iter().any(|chat| chat.view == *active)
        {
            self.active_chat = None;
        }
        self.save(cx);
        cx.notify();
    }

    /// Moves a project to `target`'s place in the sidebar, like Zed does for
    /// dragged worktrees.
    fn move_workspace(&mut self, workspace: &Path, target: usize, cx: &mut Context<Self>) {
        let Some(from) = self
            .workspaces
            .iter()
            .position(|entry| entry.path == workspace)
        else {
            return;
        };
        let target = target.min(self.workspaces.len() - 1);
        if from == target {
            return;
        }
        let entry = self.workspaces.remove(from);
        self.workspaces.insert(target, entry);
        self.save(cx);
        cx.notify();
    }

    fn toggle_workspace(&mut self, workspace: &Path, cx: &mut Context<Self>) {
        let Some(entry) = self.entry_mut(workspace) else {
            return;
        };
        entry.expanded = !entry.expanded;
        let needs_load = entry.expanded && entry.sessions_state == SessionsState::NotLoaded;
        if needs_load {
            self.load_sessions(workspace, cx);
        }
        self.save(cx);
        cx.notify();
    }

    fn load_sessions(&mut self, workspace: &Path, cx: &mut Context<Self>) {
        let path = workspace.to_path_buf();
        let listing = cx.background_spawn({
            let path = path.clone();
            async move { sessions::list_for_sidebar(&path, SESSIONS_PER_WORKSPACE) }
        });
        let task = cx.spawn(async move |this, cx| {
            let summaries = listing.await;
            this.update(cx, |this, cx| {
                if let Some(entry) = this.entry_mut(&path) {
                    entry.sessions = summaries;
                    entry.sessions_state = SessionsState::Loaded;
                    entry.refreshing = false;
                    cx.notify();
                }
            })
            .ok();
        });
        if let Some(entry) = self.entry_mut(workspace) {
            if entry.sessions_state == SessionsState::NotLoaded {
                entry.sessions_state = SessionsState::Loading;
            }
            entry.refreshing = true;
            // Replacing the task cancels an older, possibly stale listing.
            entry._load_task = task;
        }
    }

    fn new_chat(&mut self, _: &NewChat, _: &mut Window, cx: &mut Context<Self>) {
        let workspace = self
            .active_chat
            .as_ref()
            .map(|chat| chat.read(cx).workspace().to_path_buf())
            .or_else(|| self.workspaces.first().map(|entry| entry.path.clone()));
        match workspace {
            Some(workspace) => self.start_chat(&workspace, None, cx),
            None => {
                self.notice = Some((t!("hub-add-a-project-first").to_string(), Color::Warning));
                cx.notify();
            }
        }
    }

    /// Activates an already open chat for `session`, otherwise starts pi on it
    /// unless pi-gui currently holds the session.
    fn open_session(&mut self, workspace: &Path, session: PathBuf, cx: &mut Context<Self>) {
        let existing = self.entry_mut(workspace).and_then(|entry| {
            entry
                .chats
                .iter()
                .find(|chat| chat.view.read(cx).session_file() == Some(session.as_path()))
                .map(|chat| chat.view.clone())
        });
        if let Some(view) = existing {
            self.activate(view, cx);
            return;
        }

        self.opening_session = Some(session.clone());
        cx.notify();
        let workspace = workspace.to_path_buf();
        let lease = cx.background_spawn({
            let session = session.clone();
            async move { sessions::foreign_lease_holder(&session) }
        });
        self._open_task = cx.spawn(async move |this, cx| {
            let holder = lease.await;
            this.update(cx, |this, cx| {
                this.opening_session = None;
                match holder {
                Some(holder) => {
                    this.notice = Some((format!(
                        "This session is open in {holder}. Close it there first: pi does not protect a session file from two writers."
                    ), Color::Warning));
                    cx.notify();
                }
                None => this.start_chat(&workspace, Some(session), cx),
                }
            })
            .ok();
        });
    }

    fn start_chat(&mut self, workspace: &Path, session: Option<PathBuf>, cx: &mut Context<Self>) {
        self.start_chat_with(workspace, session, true, cx);
    }

    /// Starts a session; `activate` shows it in the main area.
    fn start_chat_with(
        &mut self,
        workspace: &Path,
        session: Option<PathBuf>,
        activate: bool,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ChatView>> {
        let workspace_path = workspace.to_path_buf();
        let plugins = self.plugins.clone();
        let reveal = self
            .pending_reveal
            .take_if(|(file, _)| session.as_deref() == Some(file.as_path()))
            .map(|(_, line)| line);
        let view = cx.new(|cx| ChatView::new(workspace_path, session, plugins, cx));
        if let Some(line) = reveal {
            view.update(cx, |view, cx| view.reveal_line(line, cx));
        }
        let subscription = cx.subscribe(&view, Self::on_chat_event);
        let entry = self.entry_mut(workspace)?;
        entry.expanded = true;
        entry.chats.push(OpenChat {
            view: view.clone(),
            _subscription: subscription,
        });
        self.report_session_state(&view, cx);
        if activate {
            self.activate(view.clone(), cx);
        } else {
            cx.notify();
        }
        Some(view)
    }

    /// Tells plugins that follow this session about its new summary.
    fn report_session_state(&mut self, chat: &Entity<ChatView>, cx: &mut Context<Self>) {
        let handle = chat.read(cx).handle().to_string();
        if !self.plugins.read(cx).wants_session_events(&handle) {
            return;
        }
        let info = self.session_info(chat, cx);
        self.plugins
            .update(cx, |registry, cx| registry.session_state(&handle, info, cx));
    }

    fn session_info(&self, chat: &Entity<ChatView>, cx: &App) -> Value {
        let mut info = chat.read(cx).info();
        info["active"] = json!(self.active_chat.as_ref() == Some(chat));
        info
    }

    fn chat_by_handle(&self, handle: &str, cx: &App) -> Option<Entity<ChatView>> {
        self.workspaces
            .iter()
            .flat_map(|entry| entry.chats.iter())
            .find(|chat| chat.view.read(cx).handle() == handle)
            .map(|chat| chat.view.clone())
    }

    /// `sessions.*` requests from plugins with the `sessions` permission.
    fn handle_plugin_request(&mut self, request: PluginRequest, cx: &mut Context<Self>) {
        let PluginRequest {
            reply,
            method,
            params,
        } = request;
        let plugins = self.plugins.clone();
        match method.as_str() {
            "sessions.list" => self.list_sessions_for_plugin(&params, reply, cx),
            "sessions.open" => self.open_session_for_plugin(&params, reply, cx),
            "sessions.rename" => self.rename_session_for_plugin(&params, reply, cx),
            "app.checkUpdates" => self.check_updates_for_plugin(reply, cx),
            "app.restart" => self.restart_app_for_plugin(&params, reply, cx),
            _ if method.starts_with("app.") => {
                reply.finish(&plugins, Err(format!("unknown method {method}")), cx)
            }
            _ => {
                let handle = params["session"].as_str().unwrap_or_default();
                let Some(chat) = self.chat_by_handle(handle, cx) else {
                    let error = format!("no open session \"{handle}\"; see sessions.list");
                    reply.finish(&plugins, Err(error), cx);
                    return;
                };
                match method.as_str() {
                    "sessions.get" => {
                        let info = self.session_info(&chat, cx);
                        reply.finish(&plugins, Ok(info), cx);
                    }
                    "sessions.focus" => {
                        self.activate(chat.clone(), cx);
                        let info = self.session_info(&chat, cx);
                        reply.finish(&plugins, Ok(info), cx);
                    }
                    "sessions.prompt" => {
                        chat.update(cx, |chat, cx| chat.plugin_prompt(&params, reply, cx))
                    }
                    "sessions.abort" => chat.update(cx, |chat, cx| chat.plugin_abort(reply, cx)),
                    "sessions.answer" => {
                        chat.update(cx, |chat, cx| chat.plugin_answer(&params, reply, cx))
                    }
                    "sessions.rpc" => {
                        chat.update(cx, |chat, cx| chat.plugin_rpc(&params, reply, cx))
                    }
                    "sessions.reload" => self.reload_session_for_plugin(chat, &params, reply, cx),
                    _ => reply.finish(&plugins, Err(format!("unknown method {method}")), cx),
                }
            }
        }
    }

    /// `sessions.rename`: an open session (by id or file) through its pi, a
    /// closed one through a short-lived pi, like renaming in the sidebar.
    fn rename_session_for_plugin(
        &mut self,
        params: &Value,
        reply: PluginReply,
        cx: &mut Context<Self>,
    ) {
        let plugins = self.plugins.clone();
        let name = params["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if name.is_empty() {
            reply.finish(&plugins, Err("name is empty".into()), cx);
            return;
        }
        let file = params["file"]
            .as_str()
            .filter(|file| !file.is_empty())
            .map(PathBuf::from);
        let open = match (params["session"].as_str(), &file) {
            (Some(handle), _) if !handle.is_empty() => match self.chat_by_handle(handle, cx) {
                Some(chat) => Some(chat),
                None => {
                    let error = format!("no open session \"{handle}\"; see sessions.list");
                    reply.finish(&plugins, Err(error), cx);
                    return;
                }
            },
            (_, Some(file)) => self
                .open_chats()
                .into_iter()
                .find(|chat| chat.read(cx).session_file() == Some(file.as_path())),
            _ => {
                reply.finish(&plugins, Err("give a session id or a file".into()), cx);
                return;
            }
        };
        if let Some(chat) = open {
            let command = json!({ "type": "set_session_name", "name": name });
            chat.update(cx, |chat, cx| {
                chat.plugin_rpc(&json!({ "command": command }), reply, cx)
            });
            return;
        }
        let Some(file) = file.filter(|file| file.is_file()) else {
            reply.finish(&plugins, Err("no such session file".into()), cx);
            return;
        };
        // The project whose session folder holds the file.
        let workspace = params["workspace"].as_str().map(PathBuf::from).or_else(|| {
            let folder = file.parent()?;
            self.workspaces
                .iter()
                .find(|entry| {
                    sessions::session_directories(&entry.path)
                        .iter()
                        .any(|directory| directory == folder)
                })
                .map(|entry| entry.path.clone())
        });
        let Some(workspace) = workspace else {
            reply.finish(
                &plugins,
                Err("give the session's project as workspace".into()),
                cx,
            );
            return;
        };
        // octet's store has no session name, so the app keeps one, exactly as
        // the sidebar's own rename does.
        if let Some(holder) = sessions::foreign_lease_holder(&file) {
            reply.finish(
                &plugins,
                Err(format!("the session is open in {holder}")),
                cx,
            );
            return;
        }
        self.session_names.insert(file.clone(), name.clone());
        self.save(cx);
        self.load_sessions(&workspace, cx);
        reply.finish(&plugins, Ok(json!({})), cx);
        cx.notify();
    }

    /// `sessions.reload`: a fresh agent for one session, like ⌘⇧R does for all.
    fn reload_session_for_plugin(
        &mut self,
        chat: Entity<ChatView>,
        params: &Value,
        reply: PluginReply,
        cx: &mut Context<Self>,
    ) {
        if chat.read(cx).is_running() && params["force"].as_bool() != Some(true) {
            let error = "the agent is working in this session; stop it first or pass force"
                .to_string();
            reply.finish(&self.plugins, Err(error), cx);
            return;
        }
        chat.update(cx, |chat, cx| chat.restart(cx));
        let info = self.session_info(&chat, cx);
        reply.finish(&self.plugins, Ok(info), cx);
        cx.notify();
    }

    /// `app.checkUpdates`: checks for a newer release of the app and answers
    /// with its status.
    fn check_updates_for_plugin(&mut self, reply: PluginReply, cx: &mut Context<Self>) {
        let updater = AutoUpdater::global(cx);
        let current = updater.read(cx).current_version();
        let app_check = updater.update(cx, |updater, cx| updater.check_and_wait(cx));
        cx.spawn(async move |this, cx| {
            let status = app_check.await.unwrap_or(UpdateStatus::Idle);
            this.update(cx, |this, cx| {
                let mut app = json!({ "version": current.to_string() });
                match status {
                    UpdateStatus::Ready(version) => {
                        app["status"] = json!("ready");
                        app["available"] = json!(version.to_string());
                    }
                    UpdateStatus::Failed(error) => {
                        app["status"] = json!("failed");
                        app["error"] = json!(error);
                    }
                    _ => app["status"] = json!("upToDate"),
                }
                reply.finish(&this.plugins, Ok(json!({ "app": app })), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `app.restart`: quits and starts the app again, applying a downloaded
    /// update. Answers first, so the plugin can report it.
    fn restart_app_for_plugin(
        &mut self,
        params: &Value,
        reply: PluginReply,
        cx: &mut Context<Self>,
    ) {
        let running = self
            .open_chats()
            .iter()
            .filter(|chat| chat.read(cx).is_running())
            .count();
        if running > 0 && params["force"].as_bool() != Some(true) {
            let error = format!(
                "pi is working in {running} session(s); running work would stop. Pass force to restart anyway"
            );
            reply.finish(&self.plugins, Err(error), cx);
            return;
        }
        let updater = AutoUpdater::global(cx);
        let update = match updater.read(cx).status() {
            UpdateStatus::Ready(version) => Some(version.to_string()),
            _ => None,
        };
        reply.finish(
            &self.plugins,
            Ok(json!({ "restarting": true, "update": update })),
            cx,
        );
        cx.spawn(async move |_, cx| {
            // Time for the answer to reach the plugin and its client.
            cx.background_executor()
                .timer(std::time::Duration::from_millis(800))
                .await;
            updater.update(cx, |updater, cx| updater.restart(cx));
        })
        .detach();
    }

    /// Projects in the sidebar with their recent sessions, and the open ones.
    fn list_sessions_for_plugin(
        &mut self,
        params: &Value,
        reply: PluginReply,
        cx: &mut Context<Self>,
    ) {
        let limit = params["limit"].as_u64().unwrap_or(20).clamp(1, 200) as usize;
        let projects: Vec<PathBuf> = self
            .workspaces
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        let listing = cx.background_spawn(async move {
            projects
                .into_iter()
                .map(|path| {
                    let sessions = sessions::list_sessions(&path, limit);
                    (path, sessions)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| {
                let open: Vec<Entity<ChatView>> = this
                    .workspaces
                    .iter()
                    .flat_map(|entry| entry.chats.iter().map(|chat| chat.view.clone()))
                    .collect();
                let projects: Vec<Value> = listed
                    .iter()
                    .map(|(path, summaries)| {
                        let name = this
                            .workspaces
                            .iter()
                            .find(|entry| entry.path == *path)
                            .map(|entry| entry.name.to_string());
                        let sessions: Vec<Value> = summaries
                            .iter()
                            .map(|summary| {
                                let handle = open
                                    .iter()
                                    .find(|chat| {
                                        chat.read(cx).session_file() == Some(summary.path.as_path())
                                    })
                                    .map(|chat| chat.read(cx).handle().to_string());
                                json!({
                                    "file": summary.path,
                                    "title": summary.title,
                                    "modified": summary
                                        .modified
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|age| age.as_millis() as u64)
                                        .unwrap_or_default(),
                                    "hidden": this.hidden_sessions.contains(&summary.path),
                                    "open": handle,
                                })
                            })
                            .collect();
                        json!({ "path": path, "name": name, "sessions": sessions })
                    })
                    .collect();
                let open: Vec<Value> = open
                    .iter()
                    .map(|chat| this.session_info(chat, cx))
                    .collect();
                let result = json!({ "projects": projects, "open": open });
                reply.finish(&this.plugins, Ok(result), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Opens a session file (or a new session when `file` is absent) in a
    /// project, adding the project to the sidebar if needed.
    fn open_session_for_plugin(
        &mut self,
        params: &Value,
        reply: PluginReply,
        cx: &mut Context<Self>,
    ) {
        let plugins = self.plugins.clone();
        let focus = params["focus"].as_bool().unwrap_or(false);
        let file = params["file"]
            .as_str()
            .filter(|file| !file.is_empty())
            .map(PathBuf::from);
        if let Some(file) = &file
            && let Some(chat) = self
                .workspaces
                .iter()
                .flat_map(|entry| entry.chats.iter())
                .find(|chat| chat.view.read(cx).session_file() == Some(file.as_path()))
                .map(|chat| chat.view.clone())
        {
            if focus {
                self.activate(chat.clone(), cx);
            }
            let info = self.session_info(&chat, cx);
            reply.finish(&plugins, Ok(info), cx);
            return;
        }
        let Some(workspace) = params["workspace"]
            .as_str()
            .map(PathBuf::from)
            .and_then(|path| path.canonicalize().ok())
            .filter(|path| path.is_dir())
        else {
            reply.finish(
                &plugins,
                Err("workspace: give the path of an existing project folder".into()),
                cx,
            );
            return;
        };
        if self.entry_mut(&workspace).is_none() {
            self.add_workspace(workspace.clone(), cx);
            self.save(cx);
        }
        let Some(file) = file else {
            let result = self
                .start_chat_with(&workspace, None, focus, cx)
                .map(|chat| self.session_info(&chat, cx))
                .ok_or_else(|| "pi is not ready yet".to_string());
            reply.finish(&plugins, result, cx);
            return;
        };
        if !file.is_file() {
            let error = format!("no session file {}", file.display());
            reply.finish(&plugins, Err(error), cx);
            return;
        }
        let lease = cx.background_spawn({
            let file = file.clone();
            async move { sessions::foreign_lease_holder(&file) }
        });
        cx.spawn(async move |this, cx| {
            let holder = lease.await;
            this.update(cx, |this, cx| {
                let result = match holder {
                    Some(holder) => Err(format!("the session is open in {holder}")),
                    None => this
                        .start_chat_with(&workspace, Some(file), focus, cx)
                        .map(|chat| this.session_info(&chat, cx))
                        .ok_or_else(|| "pi is not ready yet".to_string()),
                };
                reply.finish(&plugins, result, cx);
            })
            .ok();
        })
        .detach();
    }

    fn activate(&mut self, view: Entity<ChatView>, cx: &mut Context<Self>) {
        self.settings_page = None;
        self.search_open = false;
        self.active_chat = Some(view);
        self.focus_active_chat = true;
        self.notice = None;
        cx.notify();
    }

    fn on_chat_event(&mut self, chat: Entity<ChatView>, event: &ChatEvent, cx: &mut Context<Self>) {
        match event {
            ChatEvent::Changed => {
                self.report_session_state(&chat, cx);
                cx.notify();
            }
            ChatEvent::OpenSession { workspace, file } => {
                let (workspace, file) = (workspace.clone(), file.clone());
                self.open_session(&workspace, file, cx);
            }
            ChatEvent::NewSession => {
                let workspace = chat.read(cx).workspace().to_path_buf();
                self.start_chat(&workspace, None, cx);
            }
            ChatEvent::Settled => {
                // The run is written to disk now; refresh titles and order.
                let workspace = chat.read(cx).workspace().to_path_buf();
                self.load_sessions(&workspace, cx);
                // The agent may have changed files.
                if self.diff_panel.read(cx).workspace() == Some(workspace.as_path()) {
                    self.refresh_diff(cx);
                }
                if self.files_panel.read(cx).workspace() == Some(workspace.as_path()) {
                    self.refresh_files(cx);
                }
            }
        }
    }

    /// Tells session links in the transcripts which projects are in the sidebar.
    fn publish_projects(&self, cx: &mut Context<Self>) {
        let projects: Vec<PathBuf> = self
            .workspaces
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        if cx
            .try_global::<crate::session_links::KnownProjects>()
            .is_none_or(|known| known.0 != projects)
        {
            cx.set_global(crate::session_links::KnownProjects(projects));
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.publish_projects(cx);
        let Some(state_path) = self.state_path.clone() else {
            return;
        };
        let state = json!({
            "version": 1,
            "expandDetails": cx.global::<DetailsExpanded>().expanded,
            "docks": self.docks.to_json(),
            "hiddenSessions": self.hidden_sessions.iter().collect::<Vec<_>>(),
            "sessionNames": self
                .session_names
                .iter()
                .map(|(file, name)| json!({ "file": file, "name": name }))
                .collect::<Vec<_>>(),
            "workspaces": self.workspaces.iter().map(|entry| json!({
                "path": entry.path,
                "expanded": entry.expanded,
            })).collect::<Vec<_>>(),
        });
        let write = cx.background_spawn(async move { write_atomically(&state_path, &state) });
        self._save_task = cx.spawn(async move |this, cx| {
            if let Err(error) = write.await {
                eprintln!("pi-gpui: saving workspaces failed: {error}");
                this.update(cx, |this, cx| {
                    this.notice = Some((
                        t!("hub-projects-not-saved", error = error),
                        Color::Warning,
                    ));
                    cx.notify();
                })
                .ok();
            }
        });
    }

    /// Spinners in the sidebar. A running active chat already re-renders the
    /// hub (notifying a view also dirties its ancestors), so it does not count.
    ///
    /// The extensions panel's spinner lives in the main area, not the sidebar,
    /// but it is driven by the same ticker: without it here, an install that
    /// takes a minute shows a frozen spinner. A read counts too - it is short,
    /// but its spinner sits in the heading while it runs.
    fn sidebar_is_animating(&self, cx: &App) -> bool {
        matches!(self.installation, InstallationState::Checking)
            || self.reloading_sessions
            || self.opening_session.is_some()
            || self.plugins.read(cx).has_busy_status()
            || self.settings_page.as_ref().is_some_and(|page| {
                page.extensions.running.is_some()
                    || page.extensions.reading
                    || page.extensions.pi_running.is_some()
            })
            || self.workspaces.iter().any(|entry| {
                entry.refreshing
                    || entry.chats.iter().any(|chat| {
                        Some(&chat.view) != self.active_chat.as_ref()
                            && chat.view.read(cx).is_running()
                    })
            })
    }

    /// Projects and their sessions, in whichever dock holds them.
    fn render_sessions_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut workspaces = Vec::with_capacity(self.workspaces.len());
        for (index, entry) in self.workspaces.iter().enumerate() {
            workspaces.push(self.render_workspace(index, entry, cx));
        }
        v_flex()
            .size_full()
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(6.))
                    .pb(px(10.))
                    .children(workspaces),
            )
            .child(self.render_installation_status(cx))
            .into_any_element()
    }

    /// Both docks are plain sidebars, flush with the window edges.
    fn render_dock(
        &self,
        side: DockSide,
        corners: gpui::Corners<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dock = self.docks.dock(side);
        if !dock.is_shown() {
            return None;
        }
        let active = dock.active?;
        let colors = cx.theme().colors.clone();
        let content = match active {
            PanelKind::Sessions => self.render_sessions_panel(cx),
            PanelKind::Files => AnyView::from(self.files_panel.clone())
                .cached(StyleRefinement::default().size_full())
                .into_any_element(),
            PanelKind::Diff => AnyView::from(self.diff_panel.clone())
                .cached(StyleRefinement::default().size_full())
                .into_any_element(),
        };
        let body = v_flex()
            .size_full()
            .child(self.render_dock_header(side, cx))
            .child(v_flex().flex_1().min_h(px(0.)).child(content));
        let handle = div()
            .id(match side {
                DockSide::Left => "left-dock-resize",
                DockSide::Right => "right-dock-resize",
            })
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(5.))
            .map(|this| match side {
                DockSide::Left => this.right_0(),
                DockSide::Right => this.left_0(),
            })
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.resizing_dock = Some(side);
                    cx.stop_propagation();
                }),
            );
        Some(
            div()
                .relative()
                .flex_none()
                .w(px(dock.width))
                .h_full()
                .bg(colors.panel_background)
                .map(|this| match side {
                    DockSide::Left => this.rounded_bl(corners.bottom_left),
                    DockSide::Right => this.rounded_br(corners.bottom_right),
                })
                .border_color(colors.border_variant)
                .map(|this| match side {
                    DockSide::Left => this.border_r_1(),
                    DockSide::Right => this.border_l_1(),
                })
                .child(body)
                .child(handle)
                .into_any_element(),
        )
    }

    /// Tabs for the open sessions only, in sidebar order. Hidden while no
    /// session is open.
    fn render_tab_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors.clone();
        // Settings and search are pages of their own, not another session tab:
        // the strip names the page instead of listing the sessions behind it.
        // Leaving the session tabs there made the first one look like the page's
        // title.
        if let Some(page) = self.page_name() {
            let icon = if self.settings_page.is_some() {
                IconName::Gear
            } else {
                IconName::Search
            };
            return Some(self.render_page_tab(&page, icon, &colors, cx));
        }
        let tabs: Vec<AnyElement> = self
            .tab_chats()
            .into_iter()
            .enumerate()
            .map(|(index, (name, view))| self.render_tab(index + 1, &name, view, cx))
            .collect();
        if tabs.is_empty() {
            return None;
        }
        let close_all = (tabs.len() > 1).then(|| {
            div()
                .flex_none()
                .h_full()
                .px(px(4.))
                .flex()
                .items_center()
                .border_r_1()
                .border_b_1()
                .border_color(colors.border_variant)
                .child(
                    IconButton::new("close-all-tabs", IconName::CloseAll)
                        .size(ButtonSize::Compact)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text(t!("hub-close-all-sessions")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_close_all(window, cx);
                        })),
                )
        });
        Some(
            h_flex()
                .id("session-tabs")
                .flex_none()
                .w_full()
                .h(px(TAB_BAR_HEIGHT))
                .bg(colors.panel_background)
                .overflow_x_scroll()
                .children(close_all)
                .children(tabs)
                // Fills the rest of the strip and carries its bottom border.
                // Dropping a tab here moves it to the end.
                .child(
                    div()
                        .id("session-tabs-end")
                        .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                            this.move_tab(dragged.id, usize::MAX, cx);
                        }))
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .border_b_1()
                        .border_color(colors.border_variant),
                )
                .children(self.render_wide_toggle(cx))
                .into_any_element(),
        )
    }

    /// Open sessions in tab order, with their project names.
    fn tab_chats(&self) -> Vec<(SharedString, Entity<ChatView>)> {
        let mut chats: Vec<_> = self
            .workspaces
            .iter()
            .flat_map(|entry| {
                entry
                    .chats
                    .iter()
                    .map(|chat| (entry.name.clone(), chat.view.clone()))
            })
            .collect();
        // Stable: sessions never dragged keep sidebar order at the end.
        chats.sort_by_key(|(_, view)| {
            self.tab_order
                .iter()
                .position(|id| *id == view.entity_id())
                .unwrap_or(usize::MAX)
        });
        chats
    }

    /// Moves a tab to `target`'s place (`usize::MAX`: the end).
    fn move_tab(&mut self, id: gpui::EntityId, target: usize, cx: &mut Context<Self>) {
        let mut order: Vec<_> = self
            .tab_chats()
            .iter()
            .map(|(_, view)| view.entity_id())
            .collect();
        let Some(from) = order.iter().position(|tab| *tab == id) else {
            return;
        };
        let target = target.min(order.len() - 1);
        if from == target {
            return;
        }
        let tab = order.remove(from);
        order.insert(target, tab);
        self.tab_order = order;
        cx.notify();
    }

    fn render_tab(
        &self,
        number: usize,
        workspace_name: &SharedString,
        view: Entity<ChatView>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let is_active = self.settings_page.is_none()
            && !self.search_open
            && self.active_chat.as_ref() == Some(&view);
        let chat = view.read(cx);
        let title = chat.title();
        let marker = match chat.status() {
            ChatStatus::Busy => Spinner::new()
                .size(IconSize::XSmall)
                .color(Color::Accent)
                .into_any_element(),
            ChatStatus::Stopped => Indicator::dot(Color::Error).into_any_element(),
            ChatStatus::Ready => Icon::new(IconName::Message)
                .size(IconSize::XSmall)
                .color(Color::Muted)
                .into_any_element(),
        };
        let id = view.entity_id();
        let group: SharedString = format!("session-tab:{id}").into();
        let tooltip = format!("{workspace_name} › {title}");
        let index = number - 1;
        let dragged = DraggedTab {
            id,
            title: title.clone().into(),
            index,
        };
        let drop_target = colors.text_accent.opacity(0.12);
        // While ⌘ is held, the shortcut takes the close button's place.
        let end = if self.command_held && number <= 9 {
            KeyHint::new(format!("⌘{number}")).into_any_element()
        } else {
            div()
                .flex_none()
                .when(!is_active, |this| {
                    this.opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                })
                .child(
                    IconButton::new(ElementId::from(("session-tab-close", id)), IconName::Close)
                        .size(ButtonSize::Compact)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::with_optional_keys(
                            t!("hub-close-session"),
                            is_active.then(|| "⌘W".into()),
                        ))
                        .on_click(cx.listener({
                            let view = view.clone();
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.confirm_close(view.clone(), window, cx);
                            }
                        })),
                )
                .into_any_element()
        };
        h_flex()
            .id(ElementId::from(("session-tab", id)))
            .group(group.clone())
            .flex_none()
            .max_w(px(220.))
            .h_full()
            .pl(px(10.))
            .pr(px(4.))
            .gap(px(6.))
            .border_r_1()
            .border_color(colors.border_variant)
            .cursor_pointer()
            .map(|this| {
                if is_active {
                    this.bg(colors.editor_background)
                } else {
                    this.border_b_1()
                        .hover(|style| style.bg(colors.ghost_element_hover))
                }
            })
            .tooltip(Tooltip::text(tooltip))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                if dragged.index == index {
                    style
                } else {
                    style.bg(drop_target)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.move_tab(dragged.id, index, cx);
            }))
            .on_click(cx.listener({
                let view = view.clone();
                move |this, _, _, cx| this.activate(view.clone(), cx)
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener({
                    let view = view.clone();
                    move |this, _, window, cx| this.confirm_close(view.clone(), window, cx)
                }),
            )
            .child(div().flex_none().child(marker))
            .child(
                div().min_w(px(0.)).child(
                    Label::new(title)
                        .size(LabelSize::Small)
                        .color(if is_active {
                            Color::Default
                        } else {
                            Color::Muted
                        })
                        .truncate(),
                ),
            )
            .child(end)
            .into_any_element()
    }

    /// A dock with one panel shows its title; with several, a tab per panel.
    /// Right-click a tab or the title to move the panel.
    fn render_dock_header(&self, side: DockSide, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let dock = self.docks.dock(side);
        let active = dock.active;
        let tabbed = dock.panels.len() > 1;
        let title =
            if tabbed {
                h_flex()
                    .gap(px(2.))
                    .children(dock.panels.iter().map(|&kind| {
                        let selected = active == Some(kind);
                        h_flex()
                            .id(ElementId::Name(format!("dock-tab:{kind:?}").into()))
                            .flex_none()
                            .h(px(24.))
                            .px(px(6.))
                            .gap(px(5.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .when(selected, |this| this.bg(colors.ghost_element_selected))
                            .hover(|style| style.bg(colors.ghost_element_hover))
                            .when(!selected, |this| this.tooltip(Tooltip::text(kind.title())))
                            .on_click(cx.listener(move |this, _, _, cx| this.show_panel(kind, cx)))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.open_panel_menu(kind, event.position, cx);
                                }),
                            )
                            .child(Icon::new(kind.icon()).size(IconSize::Small).color(
                                if selected {
                                    Color::Default
                                } else {
                                    Color::Muted
                                },
                            ))
                            .when(selected, |this| {
                                this.child(
                                    Label::new(kind.title())
                                        .size(LabelSize::Small)
                                        .weight(FontWeight::MEDIUM),
                                )
                            })
                    }))
                    .into_any_element()
            } else {
                Label::new(active.map(PanelKind::title).unwrap_or_default())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .weight(FontWeight::MEDIUM)
                    .into_any_element()
            };
        let actions = (active == Some(PanelKind::Sessions)).then(|| {
            h_flex()
                .gap(px(2.))
                .child(
                    IconButton::new("search-sessions", IconName::Search)
                        .tooltip(Tooltip::with_keys(t!("search-title"), "⌘⇧F"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_session_search(&SearchSessions, window, cx)
                        })),
                )
                .child(
                    IconButton::new("add-workspace", IconName::Plus)
                        .tooltip(Tooltip::with_keys(t!("hub-add-project"), "⌘O"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.prompt_add_workspace(&AddWorkspace, window, cx)
                        })),
                )
        });
        h_flex()
            .id(match side {
                DockSide::Left => "left-dock-header",
                DockSide::Right => "right-dock-header",
            })
            .flex_none()
            .h(px(40.))
            .pl(px(if tabbed { 8. } else { 12. }))
            .pr(px(8.))
            .gap(px(4.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(kind) = active {
                        this.open_panel_menu(kind, event.position, cx);
                    }
                }),
            )
            .child(div().flex_1().min_w(px(0.)).flex().child(title))
            .children(actions)
            .into_any_element()
    }

    fn open_panel_menu(
        &mut self,
        kind: PanelKind,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.panel_menu = Some(PanelMenu { kind, position });
        cx.notify();
    }

    fn render_panel_menu(&self, menu: &PanelMenu, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let kind = menu.kind;
        let target = self.docks.side_of(kind).other();
        let item = |id: &'static str, icon: IconName, label: SharedString| {
            h_flex()
                .id(id)
                .h(px(28.))
                .px(px(8.))
                .gap(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|style| style.bg(colors.element_hover))
                .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Default))
                .child(Label::new(label).size(LabelSize::Small))
        };
        let move_item = match target {
            DockSide::Left => item(
                "menu-move-panel",
                IconName::PanelLeft,
                t!("hub-move-to-the-left").into(),
            ),
            DockSide::Right => item(
                "menu-move-panel",
                IconName::PanelRight,
                t!("hub-move-to-the-right").into(),
            ),
        }
        .on_click(cx.listener(move |this, _, _, cx| {
            this.panel_menu = None;
            this.move_panel(kind, target, cx);
        }));
        let hide = item(
            "menu-hide-panel",
            IconName::Close,
            t!("hub-hide-panel").into(),
        )
        .on_click(cx.listener(
            move |this, _, _, cx| {
                this.panel_menu = None;
                let side = this.docks.side_of(kind);
                this.set_dock_open(side, false, cx);
            },
        ));
        deferred(
            anchored().position(menu.position).child(
                v_flex()
                    .id("panel-menu")
                    .w(px(180.))
                    .p(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.elevated_surface_background)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.panel_menu = None;
                        cx.notify();
                    }))
                    .child(move_item)
                    .child(hide),
            ),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// What the macOS menu bar holds, for platforms without one.
    fn render_app_menu(&self, position: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let item = |id: &'static str, label: SharedString, keys: Option<&'static str>| {
            h_flex()
                .id(id)
                .h(px(28.))
                .px(px(8.))
                .gap(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|style| style.bg(colors.element_hover))
                .child(
                    div()
                        .flex_1()
                        .child(Label::new(label).size(LabelSize::Small)),
                )
                .children(keys.map(KeyHint::new))
        };
        let settings = item("app-menu-settings", t!("settings-title").into(), Some("⌘,")).on_click(cx.listener(
            |this, _, window, cx| {
                this.app_menu = None;
                this.open_settings(&OpenSettings, window, cx);
            },
        ));
        let updates = item("app-menu-updates", t!("setup-check-for-updates").into(), None).on_click(cx.listener(
            |this, _, _, cx| {
                this.app_menu = None;
                AutoUpdater::global(cx).update(cx, |updater, cx| updater.check(true, cx));
                cx.notify();
            },
        ));
        let about = item("app-menu-about", t!("hub-about").into(), None).on_click(cx.listener(
            |this, _, _, cx| {
                this.app_menu = None;
                cx.open_url(&crate::updater::repository_url());
                cx.notify();
            },
        ));
        let quit = item("app-menu-quit", t!("hub-quit").into(), Some("⌘Q")).on_click(|_, _, cx| cx.quit());
        deferred(
            anchored()
                .position(position)
                .anchor(gpui::Anchor::TopRight)
                .child(
                    v_flex()
                        .id("app-menu")
                        .w(px(220.))
                        .p(px(4.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.elevated_surface_background)
                        .shadow_lg()
                        .occlude()
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.app_menu = None;
                            cx.notify();
                        }))
                        .child(settings)
                        .child(updates)
                        .child(about)
                        .child(div().my(px(4.)).h(px(1.)).bg(colors.border_variant))
                        .child(quit),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn move_panel(&mut self, kind: PanelKind, to: DockSide, cx: &mut Context<Self>) {
        self.docks.move_panel(kind, to);
        self.save(cx);
        self.refresh_visible_panels(cx);
        cx.notify();
    }

    fn set_dock_open(&mut self, side: DockSide, open: bool, cx: &mut Context<Self>) {
        let dock = self.docks.dock_mut(side);
        if dock.panels.is_empty() || dock.open == open {
            return;
        }
        dock.open = open;
        if open {
            self.refresh_visible_panels(cx);
        } else {
            // The keyboard may have been inside the closed panel.
            self.focus_active_chat = true;
        }
        self.save(cx);
        cx.notify();
    }

    fn toggle_left_dock(&mut self, _: &ToggleLeftDock, _: &mut Window, cx: &mut Context<Self>) {
        let open = !self.docks.left.open;
        self.set_dock_open(DockSide::Left, open, cx);
    }

    fn toggle_right_dock(&mut self, _: &ToggleRightDock, _: &mut Window, cx: &mut Context<Self>) {
        let open = !self.docks.right.open;
        self.set_dock_open(DockSide::Right, open, cx);
    }

    /// Shows the panel, or hides its dock when the panel is already showing.
    fn toggle_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        if self.docks.is_visible(kind) {
            let side = self.docks.side_of(kind);
            self.set_dock_open(side, false, cx);
        } else {
            self.show_panel(kind, cx);
        }
    }

    fn toggle_files(&mut self, _: &ToggleFiles, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(PanelKind::Files, cx);
    }

    fn toggle_changes(&mut self, _: &ToggleChanges, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(PanelKind::Diff, cx);
    }

    fn show_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        self.docks.show(kind);
        self.save(cx);
        match kind {
            PanelKind::Files => self.refresh_files(cx),
            PanelKind::Diff => self.refresh_diff(cx),
            PanelKind::Sessions => {}
        }
        cx.notify();
    }

    /// Follows the active session's project; reads the disk only while visible.
    fn refresh_files(&mut self, cx: &mut Context<Self>) {
        let workspace = self
            .active_chat
            .as_ref()
            .map(|chat| chat.read(cx).workspace().to_path_buf());
        let visible = self.docks.is_visible(PanelKind::Files);
        self.files_panel.update(cx, |panel, cx| {
            panel.set_workspace(workspace, cx);
            if visible {
                panel.refresh(cx);
            }
        });
    }

    /// Follows the active session's project; reads git only while visible.
    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        let workspace = self
            .active_chat
            .as_ref()
            .map(|chat| chat.read(cx).workspace().to_path_buf());
        let visible = self.docks.is_visible(PanelKind::Diff);
        self.diff_panel.update(cx, |panel, cx| {
            panel.set_workspace(workspace, cx);
            if visible {
                panel.refresh(cx);
            }
        });
    }

    fn refresh_visible_panels(&mut self, cx: &mut Context<Self>) {
        self.refresh_files(cx);
        self.refresh_diff(cx);
    }

    fn render_workspace(
        &self,
        index: usize,
        entry: &WorkspaceEntry,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = entry.path.clone();
        // Keyed by path, not position, so hover and tooltip state follow a
        // project when it is dragged to another place.
        let workspace_id =
            |kind: &str| ElementId::Name(format!("{kind}:{}", entry.path.display()).into());
        let running = entry.has_running_chat(cx);
        let status: Option<AnyElement> = if entry.refreshing {
            Some(Spinner::new().size(IconSize::XSmall).into_any_element())
        } else if running {
            Some(Indicator::dot(Color::Accent).into_any_element())
        } else {
            None
        };
        let (chevron, folder) = if entry.expanded {
            (IconName::ChevronDown, IconName::FolderOpen)
        } else {
            (IconName::ChevronRight, IconName::Folder)
        };

        let row_actions = h_flex()
            .gap(px(2.))
            .child(
                IconButton::new(("new-chat", index), IconName::Plus)
                    .size(ButtonSize::Compact)
                    .icon_size(IconSize::XSmall)
                    .tooltip(Tooltip::with_keys(t!("chat-new-session"), "⌘N"))
                    .on_click(cx.listener({
                        let path = path.clone();
                        move |this, _, _, cx| this.start_chat(&path, None, cx)
                    })),
            )
            .child(
                IconButton::new(("remove-workspace", index), IconName::Close)
                    .size(ButtonSize::Compact)
                    .icon_size(IconSize::XSmall)
                    .disabled(running)
                    .tooltip(Tooltip::text(if running {
                        t!("hub-remove-while-running")
                    } else {
                        t!("hub-remove-project")
                    }))
                    .on_click(cx.listener({
                        let path = path.clone();
                        move |this, _, _, cx| this.remove_workspace(&path, cx)
                    })),
            );

        let header = ListItem::new(workspace_id("workspace"))
            .start_slot(
                h_flex()
                    .gap(px(4.))
                    .child(
                        Icon::new(chevron)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(Icon::new(folder).size(IconSize::Small).color(Color::Muted)),
            )
            .child(
                Label::new(entry.name.clone())
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when_some(status, |this, status| this.end_slot(status))
            .end_hover_slot(row_actions)
            .tooltip(Tooltip::text(path.display().to_string()))
            .on_click(cx.listener({
                let path = path.clone();
                move |this, _, _, cx| this.toggle_workspace(&path, cx)
            }));

        let mut rows = Vec::new();
        if entry.expanded {
            let all = self.session_rows(entry, cx);
            let hidden_count = all.iter().filter(|row| row.hidden).count();
            let show_hidden = self.show_hidden.contains(&entry.path);
            for row in all {
                if row.hidden && !show_hidden {
                    continue;
                }
                rows.push(self.render_session_row(row, cx));
            }
            if hidden_count > 0 {
                let label = if show_hidden {
                    t!("hub-hide-hidden-sessions").to_string()
                } else if hidden_count == 1 {
                    "1 hidden session".to_string()
                } else {
                    format!("{hidden_count} hidden sessions")
                };
                rows.push(
                    ListItem::new(("show-hidden", index))
                        .indent_level(1)
                        .start_slot(
                            div().w(px(12.)).flex().justify_center().child(
                                Icon::new(if show_hidden {
                                    IconName::Eye
                                } else {
                                    IconName::EyeOff
                                })
                                .size(IconSize::XSmall)
                                .color(Color::Placeholder),
                            ),
                        )
                        .child(
                            Label::new(label)
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                        .on_click(cx.listener({
                            let path = path.clone();
                            move |this, _, _, cx| {
                                if !this.show_hidden.remove(&path) {
                                    this.show_hidden.insert(path.clone());
                                }
                                cx.notify();
                            }
                        }))
                        .into_any_element(),
                );
            }
            if rows.is_empty() {
                let placeholder = match entry.sessions_state {
                    SessionsState::Loaded => h_flex().child(
                        Label::new(t!("hub-no-sessions-yet"))
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    ),
                    SessionsState::Loading | SessionsState::NotLoaded => h_flex()
                        .gap(px(6.))
                        .child(Spinner::new().size(IconSize::XSmall))
                        .child(LoadingLabel::new(t!("hub-loading-sessions")).size(LabelSize::Small)),
                };
                rows.push(
                    div()
                        .id(("sessions-placeholder", index))
                        .h(px(26.))
                        .pl(px(26.))
                        .flex()
                        .items_center()
                        .child(placeholder)
                        .into_any_element(),
                );
            }
        }

        let dragged = DraggedWorkspace {
            path: path.clone(),
            name: entry.name.clone(),
            index,
        };
        let header = div()
            .id(workspace_id("workspace-drag"))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .child(header);

        let drop_target = cx.theme().colors.text_accent.opacity(0.12);
        v_flex()
            .id(workspace_id("workspace-block"))
            .mb(px(2.))
            .rounded(px(5.))
            .drag_over::<DraggedWorkspace>(move |style, dragged, _, _| {
                if dragged.index == index {
                    style
                } else {
                    style.bg(drop_target)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedWorkspace, _, cx| {
                this.move_workspace(&dragged.path, index, cx);
            }))
            .child(header)
            .children(rows)
            .into_any_element()
    }

    /// Session rows of a workspace in sidebar order: open chats that are not
    /// in the listing yet (new sessions), then the listing.
    fn session_rows(&self, entry: &WorkspaceEntry, cx: &App) -> Vec<SessionRow> {
        let mut rows = Vec::new();
        for chat in &entry.chats {
            let view = chat.view.read(cx);
            let listed = view
                .session_file()
                .is_some_and(|file| entry.sessions.iter().any(|summary| summary.path == file));
            if !listed {
                rows.push(SessionRow {
                    id: ElementId::from(("open-chat", chat.view.entity_id())),
                    title: view.title(),
                    open_chat: Some(chat.view.clone()),
                    workspace: entry.path.clone(),
                    file: view.session_file().map(Path::to_path_buf),
                    age: None,
                    hidden: false,
                });
            }
        }
        for summary in &entry.sessions {
            let open = entry
                .chats
                .iter()
                .find(|chat| chat.view.read(cx).session_file() == Some(summary.path.as_path()))
                .map(|chat| chat.view.clone());
            // A name the user gave wins: on octet it is the only place a name
            // exists, and on pi it matches what pi itself stored.
            let title = open
                .as_ref()
                .map_or_else(|| summary.title.clone(), |view| view.read(cx).title());
            let title = self
                .session_names
                .get(&summary.path)
                .cloned()
                .unwrap_or(title);
            let is_active = open.is_some() && open == self.active_chat;
            rows.push(SessionRow {
                id: ElementId::Path(summary.path.as_path().into()),
                title,
                open_chat: open,
                workspace: entry.path.clone(),
                file: Some(summary.path.clone()),
                age: Some(sessions::relative_age(summary.modified)),
                // The session being worked on stays visible even if hidden.
                hidden: self.hidden_sessions.contains(&summary.path) && !is_active,
            });
        }
        rows
    }

    /// ⌘1…⌘9: switches to the n-th open session tab.
    fn select_session(&mut self, action: &SelectSession, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, view)) = self
            .tab_chats()
            .into_iter()
            .nth(action.index.saturating_sub(1))
        {
            self.activate(view, cx);
        }
    }

    fn render_session_row(&self, row: SessionRow, cx: &mut Context<Self>) -> AnyElement {
        let is_active = row
            .open_chat
            .as_ref()
            .is_some_and(|view| self.active_chat.as_ref() == Some(view));
        let is_running = row
            .open_chat
            .as_ref()
            .is_some_and(|view| view.read(cx).is_running());
        let is_busy = row.file.as_ref().is_some_and(|file| {
            self.opening_session.as_ref() == Some(file) || self.renaming_sessions.contains(file)
        });

        let marker = if is_running || is_busy {
            Spinner::new()
                .size(IconSize::XSmall)
                .color(if is_running {
                    Color::Accent
                } else {
                    Color::Muted
                })
                .into_any_element()
        } else if row.open_chat.is_some() {
            Indicator::dot(Color::Muted).into_any_element()
        } else {
            div().into_any_element()
        };

        let renaming = self
            .renaming
            .as_ref()
            .filter(|renaming| renaming.matches(&row))
            .map(|renaming| renaming.input.clone());

        let on_click = {
            let workspace = row.workspace.clone();
            let open_chat = row.open_chat.clone();
            let file = row.file.clone();
            cx.listener(
                move |this, _: &ClickEvent, _, cx| match (&open_chat, &file) {
                    (Some(view), _) => this.activate(view.clone(), cx),
                    (None, Some(file)) => this.open_session(&workspace, file.clone(), cx),
                    (None, None) => {}
                },
            )
        };

        let title: AnyElement =
            match renaming {
                Some(input) => div()
                    .flex_1()
                    .key_context(RENAME_CONTEXT)
                    .on_action(
                        cx.listener(|this, _: &crate::chat::Submit, _, cx| this.commit_rename(cx)),
                    )
                    .on_action(cx.listener(|this, _: &CancelRename, window, cx| {
                        this.cancel_rename(window, cx)
                    }))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| this.commit_rename(cx)))
                    .child(input)
                    .into_any_element(),
                None => Label::new(row.title.clone())
                    .size(LabelSize::Small)
                    .color(if is_active {
                        Color::Default
                    } else if row.hidden {
                        Color::Placeholder
                    } else {
                        Color::Muted
                    })
                    .truncate()
                    .into_any_element(),
            };

        let menu_button = IconButton::new(
            ElementId::Name(format!("session-menu:{}", row.id).into()),
            IconName::Ellipsis,
        )
        .size(ButtonSize::Compact)
        .icon_size(IconSize::XSmall)
        .tooltip(Tooltip::text(t!("hub-more")))
        .on_click(cx.listener({
            let row = row.clone();
            move |this, _, window, cx| {
                this.session_menu = Some(SessionMenu {
                    row: row.clone(),
                    position: window.mouse_position(),
                });
                cx.notify();
            }
        }));
        let hide_button = row.file.clone().map(|file| {
            let hidden = self.hidden_sessions.contains(&file);
            IconButton::new(
                ElementId::Name(format!("session-hide:{}", row.id).into()),
                if hidden {
                    IconName::Eye
                } else {
                    IconName::EyeOff
                },
            )
            .size(ButtonSize::Compact)
            .icon_size(IconSize::XSmall)
            .tooltip(Tooltip::text(if hidden { t!("plugin-show") } else { t!("plugin-hide") }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_hidden(file.clone(), cx);
            }))
        });
        let close_button = row.open_chat.clone().map(|view| {
            IconButton::new(
                ElementId::Name(format!("session-close:{}", row.id).into()),
                IconName::Close,
            )
            .size(ButtonSize::Compact)
            .icon_size(IconSize::XSmall)
            .tooltip(Tooltip::with_optional_keys(
                t!("hub-close-session"),
                is_active.then(|| "⌘W".into()),
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.confirm_close(view.clone(), window, cx);
            }))
        });
        // ⌘ held: one click moves the session to the Trash, no question asked.
        let quick_delete = (self.command_held && row.file.is_some() && !is_running).then(|| {
            let row = row.clone();
            IconButton::new(
                ElementId::Name(format!("session-delete:{}", row.id).into()),
                IconName::Trash,
            )
            .size(ButtonSize::Compact)
            .icon_size(IconSize::XSmall)
            .icon_color(Color::Error)
            .tooltip(Tooltip::text(t!("hub-move-to-trash")))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.delete_session(row.clone(), cx);
            }))
        });
        let hover_buttons = match quick_delete {
            Some(delete) => h_flex().child(delete),
            None => h_flex()
                .gap(px(2.))
                .children(hide_button)
                .child(menu_button)
                .children(close_button),
        };

        let item = ListItem::new(row.id.clone())
            .indent_level(1)
            .toggle_state(is_active)
            .start_slot(div().w(px(12.)).flex().justify_center().child(marker))
            .child(title)
            .on_click(on_click);
        item.when_some(row.age.clone(), |item, age| {
            item.end_slot(
                Label::new(age)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder),
            )
        })
        .end_hover_slot(hover_buttons)
        .into_any_element()
    }

    fn render_session_menu(&self, menu: &SessionMenu, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let row = menu.row.clone();
        let running = row
            .open_chat
            .as_ref()
            .is_some_and(|view| view.read(cx).is_running());
        let hidden = row
            .file
            .as_ref()
            .is_some_and(|file| self.hidden_sessions.contains(file));
        let item =
            |id: &'static str, icon: IconName, label: SharedString, color: Color, enabled: bool| {
                h_flex()
                    .id(id)
                    .h(px(28.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(5.))
                    .when(enabled, |this| {
                        this.cursor_pointer()
                            .hover(|style| style.bg(colors.element_hover))
                    })
                    .when(!enabled, |this| this.opacity(0.45))
                    .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                    .child(Label::new(label).size(LabelSize::Small).color(color))
            };

        let rename = item(
            "menu-rename",
            IconName::Pencil,
            t!("hub-rename").into(),
            Color::Default,
            true,
        )
        .on_click(cx.listener({
            let row = row.clone();
            move |this, _, window, cx| {
                this.session_menu = None;
                this.start_rename(row.clone(), window, cx);
            }
        }));
        let has_file = row.file.is_some();
        let hide = item(
            "menu-hide",
            if hidden {
                IconName::Eye
            } else {
                IconName::EyeOff
            },
            if hidden {
                t!("hub-show-session").into()
            } else {
                t!("hub-hide-session").into()
            },
            Color::Default,
            has_file,
        )
        .on_click(cx.listener({
            let file = row.file.clone();
            move |this, _, _, cx| {
                this.session_menu = None;
                if let Some(file) = &file {
                    this.toggle_hidden(file.clone(), cx);
                }
            }
        }));
        let close = row.open_chat.clone().map(|view| {
            item(
                "menu-close",
                IconName::Close,
                t!("hub-close-session").into(),
                Color::Default,
                true,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.session_menu = None;
                this.confirm_close(view.clone(), window, cx);
            }))
        });
        let delete = item(
            "menu-delete",
            IconName::Trash,
            t!("hub-delete-menu").into(),
            Color::Error,
            has_file && !running,
        )
        .on_click(cx.listener({
            let row = row.clone();
            move |this, _, window, cx| {
                this.session_menu = None;
                this.confirm_delete(row.clone(), running, window, cx);
            }
        }));

        deferred(
            anchored().position(menu.position).child(
                v_flex()
                    .id("session-menu")
                    .w(px(190.))
                    .p(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.elevated_surface_background)
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.session_menu = None;
                        cx.notify();
                    }))
                    .child(rename)
                    .child(hide)
                    .children(close)
                    .child(div().my(px(4.)).h(px(1.)).bg(colors.border_variant))
                    .child(delete),
            ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn start_rename(&mut self, row: SessionRow, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut input = TextInput::single_line(t!("hub-session-name"), cx);
            input.set_text(row.title.clone(), cx);
            input
        });
        window.focus(&input.read(cx).focus_handle(cx), cx);
        input.update(cx, |input, cx| input.select_all_text(cx));
        self.renaming = Some(Renaming { row, input });
        cx.notify();
    }

    fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            self.focus_active_chat = true;
            window.refresh();
            cx.notify();
        }
    }

    /// Applies the name through pi: the open chat's process, or a short-lived
    /// pi process for a session that is not open.
    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        self.focus_active_chat = true;
        cx.notify();
        let name = renaming.input.read(cx).text().trim().to_string();
        let row = renaming.row;
        if name.is_empty() || name == row.title {
            return;
        }
        // octet records no session name, so the app keeps it: the row reads
        // this map, and opening the session does not undo it.
            if crate::octet::enabled()
            && let Some(file) = row.file.clone()
        {
            self.session_names.insert(file, name.clone());
            self.save(cx);
            self.load_sessions(&row.workspace, cx);
            if let Some(view) = &row.open_chat {
                view.update(cx, |chat, _| chat.set_session_name(name.clone()));
            }
            cx.notify();
            return;
        }
        if let Some(view) = &row.open_chat {
            view.update(cx, |chat, _| chat.rename(&name));
            return;
        }
        // A session no window has open: the name lives in the app's own map,
        // since the store records none. The lease check still applies, so a
        // terminal running the same session is not silently overridden.
        let Some(file) = row.file.clone() else {
            return;
        };
        if let Some(holder) = sessions::foreign_lease_holder(&file) {
            self.notice = Some((
                format!("This session is open in {holder}. Rename it there or close it first."),
                Color::Warning,
            ));
            cx.notify();
            return;
        }
        self.session_names.insert(file.clone(), name);
        self.save(cx);
        self.load_sessions(&row.workspace, cx);
        cx.notify();
    }

    fn toggle_hidden(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        if !self.hidden_sessions.remove(&file) {
            self.hidden_sessions.insert(file);
        }
        self.save(cx);
        cx.notify();
    }

    /// ⌘W: closes the session on screen.
    fn close_active_chat(&mut self, _: &CloseChat, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.active_chat.clone() {
            self.confirm_close(view, window, cx);
        }
    }

    /// Closes every open session, asking first while pi is working in any.
    fn confirm_close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chats = self.open_chats();
        let running = chats
            .iter()
            .filter(|chat| chat.read(cx).is_running())
            .count();
        if running == 0 {
            for chat in &chats {
                self.close_chat(chat, cx);
            }
            return;
        }
        let question = match running {
            1 => "pi is working in a session. Close all anyway?".to_string(),
            count => format!("pi is working in {count} sessions. Close all anyway?"),
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &question,
            Some(&t!("hub-close-all-about")),
            &[t!("hub-close-all").as_str(), t!("hub-cancel").as_str()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await.ok() != Some(0) {
                return;
            }
            this.update(cx, |this, cx| {
                for chat in &chats {
                    this.close_chat(chat, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Closes an open session, asking first while pi is working in it.
    fn confirm_close(
        &mut self,
        view: Entity<ChatView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !view.read(cx).is_running() {
            self.close_chat(&view, cx);
            return;
        }
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!("Close \"{}\"?", sessions::one_line(&view.read(cx).title(), 60)),
            Some(&t!("hub-close-about")),
            &[t!("login-close").as_str(), t!("hub-cancel").as_str()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await.ok() != Some(0) {
                return;
            }
            this.update(cx, |this, cx| this.close_chat(&view, cx)).ok();
        })
        .detach();
    }

    /// Stops the session's pi (dropping the chat closes its stdin) and keeps
    /// the session file, so it can be opened again from the sidebar.
    fn close_chat(&mut self, view: &Entity<ChatView>, cx: &mut Context<Self>) {
        let Some(index) = self
            .workspaces
            .iter()
            .position(|entry| entry.chats.iter().any(|chat| &chat.view == view))
        else {
            return;
        };
        let entry = &mut self.workspaces[index];
        let position = entry.chats.iter().position(|chat| &chat.view == view);
        entry.chats.retain(|chat| &chat.view != view);
        let workspace = entry.path.clone();
        if self.active_chat.as_ref() == Some(view) {
            // The neighbour in the same project takes its place, if any.
            let next = position.and_then(|position| {
                let chats = &self.workspaces[index].chats;
                chats
                    .get(position)
                    .or_else(|| chats.last())
                    .map(|chat| chat.view.clone())
            });
            match next {
                Some(next) => self.activate(next, cx),
                None => {
                    self.active_chat = None;
                    self.focus_active_chat = true;
                }
            }
        }
        // A session started here may have just been written; list it.
        self.load_sessions(&workspace, cx);
        cx.notify();
    }

    fn confirm_delete(
        &mut self,
        row: SessionRow,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if running || row.file.is_none() {
            return;
        }
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!("Delete \"{}\"?", sessions::one_line(&row.title, 60)),
            Some(&t!("hub-delete-about")),
            &[t!("hub-delete-confirm").as_str(), t!("hub-cancel").as_str()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await.ok() != Some(0) {
                return;
            }
            this.update(cx, |this, cx| this.delete_session(row, cx))
                .ok();
        })
        .detach();
    }

    fn delete_session(&mut self, row: SessionRow, cx: &mut Context<Self>) {
        let Some(file) = row.file.clone() else {
            return;
        };
        if let Some(holder) = sessions::foreign_lease_holder(&file) {
            self.notice = Some((
                format!("This session is open in {holder}. Close it there first."),
                Color::Warning,
            ));
            cx.notify();
            return;
        }
        // Close our pi process for it first (dropping the chat closes stdin).
        if let Some(view) = &row.open_chat {
            if self.active_chat.as_ref() == Some(view) {
                self.active_chat = None;
            }
            if let Some(entry) = self.entry_mut(&row.workspace) {
                entry.chats.retain(|chat| &chat.view != view);
            }
        }
        // octet keeps its own `.trash` beside the session, which is where its
        // own delete puts a file; a pi session still goes to the system Trash.
            if crate::octet::enabled() && crate::octet::sessions::owns(&file) {
            match crate::octet::sessions::trash(&file) {
                Ok(_) => {
                    self.hidden_sessions.remove(&file);
                    self.save(cx);
                }
                Err(error) => {
                    self.notice = Some((
                        format!("Could not delete the session: {error}"),
                        Color::Warning,
                    ));
                    cx.notify();
                }
            }
            return;
        }
        match platform::move_to_trash(&file) {
            Ok(()) => {
                self.hidden_sessions.remove(&file);
                self.save(cx);
            }
            Err(error) => {
                self.notice = Some((
                    format!("Could not delete the session: {error}"),
                    Color::Warning,
                ));
            }
        }
        self.load_sessions(&row.workspace, cx);
        cx.notify();
    }

    fn render_installation_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let footer = v_flex()
            .flex_none()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .border_t_1()
            .border_color(colors.border_variant);
        let status: AnyElement = match &self.installation {
            InstallationState::Checking => h_flex()
                .gap(px(6.))
                .child(Spinner::new().size(IconSize::XSmall))
                .child(LoadingLabel::new(t!("chat-starting-agent")).size(LabelSize::Small))
                .into_any_element(),
            InstallationState::Ready => h_flex()
                .gap(px(6.))
                .child(self.render_pi_version())
                .child(div().flex_1())
                .into_any_element(),
        };

        // The status bar's right end holds the one way into Settings that is
        // visible from the main window: macOS keeps Settings in the app menu
        // and ⌘, only, which a new user does not find.
        let settings = IconButton::new("footer-settings", IconName::Gear)
            .size(ButtonSize::Compact)
            .icon_size(IconSize::XSmall)
            .tooltip(Tooltip::with_keys(t!("settings-title"), "⌘,"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_settings(&OpenSettings, window, cx)
            }));

        footer.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(div().flex_1().min_w(px(0.)).child(status))
                .child(settings),
        )
    }

    /// The name of the full-page surface on screen, if one is open.
    fn page_name(&self) -> Option<String> {
        if self.settings_page.is_some() {
            Some(t!("settings-title"))
        } else if self.search_open {
            Some(t!("titlebar-search"))
        } else {
            None
        }
    }

    /// The tab that stands for a full-page surface: the page's name, its icon,
    /// and its close button. Same strip as the session tabs so the two line up.
    /// The wide-screen switch at the right end of the session tab strip: it
    /// belongs to one session, so it appears only when one is open.
    fn render_wide_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.active_chat.clone()?;
        let wide = chat.read(cx).wide();
        Some(
            div()
                .flex_none()
                .h_full()
                .pr(px(8.))
                .pl(px(4.))
                .gap(px(2.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(cx.theme().colors.border_variant)
                .child(
                    IconButton::new("copy-session", IconName::Copy)
                        .size(ButtonSize::Compact)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text(t!("hub-copy-session")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let Some(chat) = this.active_chat.clone() else {
                                return;
                            };
                            let text = chat.read(cx).transcript_text();
                            if text.trim().is_empty() {
                                this.notice = Some((
                                    t!("hub-nothing-to-copy-yet"),
                                    Color::Muted,
                                ));
                            } else {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                                this.notice = Some((
                                    t!("hub-copied-the-session"),
                                    Color::Default,
                                ));
                            }
                            cx.notify();
                        })),
                )
                .child(
                    IconButton::new("toggle-wide", IconName::Wide)
                        .size(ButtonSize::Compact)
                        .icon_size(IconSize::Small)
                        .toggle_state(wide)
                        .tooltip(Tooltip::text(if wide {
                            t!("hub-width-readable")
                        } else {
                            t!("hub-width-full")
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(chat) = this.active_chat.clone() {
                                chat.update(cx, |chat, cx| chat.toggle_wide(cx));
                            }
                        })),
                )
                .into_any_element(),
        )
    }

    fn render_page_tab(
        &self,
        name: &str,
        icon: IconName,
        colors: &crate::ui::ThemeColors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id("page-tab")
            .flex_none()
            // The whole strip, like `render_tab_bar`'s session version: a bare
            // tab would grow to fill the column and squeeze the page out of it.
            .w_full()
            .h(px(TAB_BAR_HEIGHT))
            .bg(colors.panel_background)
            .border_b_1()
            .border_color(colors.border_variant)
            .child(
                h_flex()
                    .flex_none()
                    .h_full()
                    .px(px(10.))
                    .gap(px(6.))
                    .border_r_1()
                    .border_color(colors.border_variant)
                    .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
                    .child(Label::new(name).size(LabelSize::Small).color(Color::Default))
                    .child(
                        IconButton::new("page-tab-close", IconName::Close)
                            .size(ButtonSize::Compact)
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::with_keys(
                                if name == t!("settings-title") {
                                    t!("hub-close-settings")
                                } else {
                                    t!("search-close-search")
                                },
                                "Esc",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.settings_page.is_some() {
                                    this.close_settings(cx);
                                } else {
                                    this.close_session_search(cx);
                                }
                            })),
                    ),
            )
            .into_any_element()
    }


    fn open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        let settings = Settings::get(cx).clone();
        let text_field =
            |value: SharedString, placeholder: &'static str, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    let mut input = TextInput::single_line(placeholder, cx);
                    input.set_text(value, cx);
                    input
                })
            };
        self.search_open = false;
        if self.settings_page.is_none() {
            self.settings_page = Some(SettingsPage {
                scroll: gpui::ScrollHandle::new(),
                section: SettingsSection::default(),
                ui_font: text_field(settings.ui_font_family.clone(), ".SystemUIFont", cx),
                code_font: text_field(settings.buffer_font_family.clone(), "JetBrains Mono NL", cx),
                plugin_fields: Default::default(),
                language_open: false,
                language_closed_at: None,
                extensions: ExtensionsPage {
                    pi_input: Some(text_field(
                        SharedString::default(),
                        "npm:pi-btw, git:github.com/you/ext, or a path",
                        cx,
                    )),
                    ..ExtensionsPage::default()
                },
            });
            self.ensure_plugin_fields(cx);
                    self.read_extensions(cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// A text field for every text or number plugin setting on the page.
    fn ensure_plugin_fields(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.settings_page else {
            return;
        };
        let settings = Settings::get(cx).clone();
        let missing: Vec<PluginSetting> = self
            .plugins
            .read(cx)
            .settings_sections()
            .into_iter()
            .flat_map(|(_, settings)| settings)
            .filter(|setting| {
                matches!(
                    setting.kind,
                    SettingKind::Text { .. } | SettingKind::Number { .. }
                ) && !page.plugin_fields.contains_key(&setting.full_key())
            })
            .collect();
        let mut fields = Vec::new();
        for setting in missing {
            let value = setting.text(&setting.value(&settings));
            let input = cx.new(|cx| {
                let placeholder = match &setting.kind {
                    SettingKind::Text { placeholder, .. } => placeholder.clone(),
                    _ => SharedString::default(),
                };
                let mut input = TextInput::single_line(placeholder, cx);
                input.set_text(value, cx);
                if matches!(setting.kind, SettingKind::Text { secret: true, .. }) {
                    input.set_masked(true, cx);
                }
                input
            });
            fields.push((setting.full_key(), input));
        }
        if let Some(page) = &mut self.settings_page {
            page.plugin_fields.extend(fields);
        }
    }

    /// Saves a plugin text or number field when it is confirmed or loses
    /// focus; a value that does not fit goes back to the saved one.
    fn commit_plugin_field(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(input) = self
            .settings_page
            .as_ref()
            .and_then(|page| page.plugin_fields.get(key))
            .cloned()
        else {
            return;
        };
        let Some(setting) = self.plugins.read(cx).setting(key).cloned() else {
            return;
        };
        let current = setting.value(Settings::get(cx));
        let text = input.read(cx).text().to_string();
        match setting.parse_text(&text) {
            Some(value) if value != current => settings::set(cx, key, value),
            Some(_) => {}
            None => {
                let saved = setting.text(&current);
                input.update(cx, |input, cx| input.set_text(saved, cx));
                self.notice = Some((
                    format!("\"{text}\" does not fit {}.", setting.title),
                    Color::Warning,
                ));
                cx.notify();
            }
        }
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_page.take().is_some() {
            self.focus_active_chat = true;
            cx.notify();
        }
    }

    /// Saves a font field when it is confirmed or loses focus.
    fn commit_font_field(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let Some(page) = &self.settings_page else {
            return;
        };
        let input = if key == "ui_font_family" {
            &page.ui_font
        } else {
            &page.code_font
        };
        let text = input.read(cx).text().trim().to_string();
        let current = match key {
            "ui_font_family" => Settings::get(cx).ui_font_family.to_string(),
            _ => Settings::get(cx).buffer_font_family.to_string(),
        };
        if !text.is_empty() && text != current {
            settings::set(cx, key, json!(text));
        }
    }

    /// Zed-style settings: a sidebar of sections on the left, and the rows of
    /// the selected one on the right. Each row explains a setting and changes
    /// it in place; the JSON file stays the source of truth and is one click
    /// away in About.
    fn render_settings_page(&self, page: &SettingsPage, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let current = Settings::get(cx).clone();
        let file = cx.global::<settings::SettingsFile>();
        let path = file.path.clone();
        let error = file.error.clone();

        let row = |title: SharedString, description: SharedString, control: AnyElement| {
            h_flex()
                .gap(px(24.))
                .py(px(12.))
                .border_b_1()
                .border_color(colors.border_variant)
                .child(
                    v_flex()
                        .flex_1()
                        // A wide control (many themes) must not squeeze the
                        // text into a column of single letters.
                        .min_w(px(160.))
                        .gap(px(2.))
                        .child(Label::new(title))
                        .child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
                .child(div().min_w(px(0.)).child(control))
                .into_any_element()
        };
        let group = |title: SharedString| {
            div().pt(px(24.)).pb(px(4.)).child(
                Label::new(title)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .weight(FontWeight::MEDIUM),
            )
        };

        let theme_options = [
            (settings::THEME_SYSTEM, t!("settings-mode-system")),
            (settings::THEME_LIGHT, "Ayu Light".to_string()),
            (settings::THEME_DARK, "Ayu Dark".to_string()),
        ];
        // A segmented control, as in Zed's settings.
        let theme_control = h_flex()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(7.))
            .border_1()
            .border_color(colors.border_variant)
            .bg(colors.element_background)
            .children(theme_options.into_iter().map(|(value, label)| {
                let selected = current.theme == value;
                div()
                    .id(ElementId::Name(format!("theme-{value}").into()))
                    .h(px(24.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .border_1()
                    .cursor_pointer()
                    .when(selected, |this| {
                        this.bg(colors.elevated_surface_background)
                            .border_color(colors.border)
                    })
                    .when(!selected, |this| {
                        this.border_color(gpui::transparent_black())
                            .hover(|style| style.bg(colors.ghost_element_hover))
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        settings::set(cx, "theme", json!(value));
                    }))
                    .child(Label::new(label).size(LabelSize::Small).color(if selected {
                        Color::Default
                    } else {
                        Color::Muted
                    }))
            }))
            .into_any_element();

        let user_themes = cx.global::<settings::UserThemes>();
        let themes_directory = user_themes.directory.clone();
        let theme_names: Vec<SharedString> = user_themes
            .themes
            .iter()
            .map(|theme| theme.name.clone())
            .collect();
        let theme_problems: Vec<String> = user_themes
            .theme_error
            .iter()
            .cloned()
            .chain(
                user_themes
                    .errors
                    .iter()
                    .map(|error| t!("settings-theme-not-loaded", error = error)),
            )
            .collect();
        let custom_chips = (!theme_names.is_empty()).then(|| {
            h_flex()
                .flex_wrap()
                .min_w(px(0.))
                .max_w(px(320.))
                .p(px(2.))
                .gap(px(2.))
                .rounded(px(7.))
                .border_1()
                .border_color(colors.border_variant)
                .bg(colors.element_background)
                .children(theme_names.into_iter().map(|name| {
                    let selected = current.theme.eq_ignore_ascii_case(&name);
                    div()
                        .id(ElementId::Name(format!("user-theme-{name}").into()))
                        .h(px(24.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .border_1()
                        .cursor_pointer()
                        .when(selected, |this| {
                            this.bg(colors.elevated_surface_background)
                                .border_color(colors.border)
                        })
                        .when(!selected, |this| {
                            this.border_color(gpui::transparent_black())
                                .hover(|style| style.bg(colors.ghost_element_hover))
                        })
                        .on_click({
                            let name = name.clone();
                            cx.listener(move |_, _, _, cx| {
                                settings::set(cx, "theme", json!(name.to_string()));
                            })
                        })
                        .child(Label::new(name).size(LabelSize::Small).color(if selected {
                            Color::Default
                        } else {
                            Color::Muted
                        }))
                }))
        });
        let custom_control = h_flex()
            .flex_wrap()
            .justify_end()
            .gap(px(6.))
            .children(custom_chips)
            .child(
                Button::new("new-theme", t!("settings-new-theme"))
                    .icon(IconName::Plus)
                    .on_click(
                        cx.listener(|this, _, _, cx| match settings::create_theme_file() {
                            Ok((path, name)) => {
                                settings::set(cx, "theme", json!(name));
                                open_in_editor(&path);
                            }
                            Err(error) => {
                                this.notice = Some((
                                    format!("Could not create a theme: {error}"),
                                    Color::Warning,
                                ));
                                cx.notify();
                            }
                        }),
                    ),
            )
            .child(
                IconButton::new("open-themes-folder", IconName::FolderOpen)
                    .tooltip(Tooltip::text("Open the themes folder"))
                    .on_click(move |_, _, _| {
                        std::fs::create_dir_all(&themes_directory).ok();
                        platform::reveal_in_file_manager(&themes_directory);
                    }),
            )
            .into_any_element();
        let themes_label = sessions::display_path(&settings::themes_directory());
        let theme_banner = (!theme_problems.is_empty()).then(|| {
            v_flex()
                .mt(px(8.))
                .gap(px(4.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(colors.warning_background)
                .children(theme_problems.into_iter().map(|problem| {
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::Warning)
                                .size(IconSize::XSmall)
                                .color(Color::Warning),
                        )
                        .child(Label::new(problem).size(LabelSize::Small))
                }))
        });

        // The language of the interface: the system's, or one of the catalogs.
        // A dropdown, since the list grows with every catalog that ships and
        // every language file the user adds beside them.
        let languages = cx.global::<crate::i18n::UserLanguages>();
        let language_setting = current.language.clone();
        let follows_system = language_setting.eq_ignore_ascii_case(crate::i18n::SYSTEM);
        let language_options: Vec<(String, String, bool)> = std::iter::once((
            crate::i18n::SYSTEM.to_string(),
            t!("settings-language-system"),
            follows_system,
        ))
        .chain(languages.available.iter().map(|language| {
            (
                language.code.clone(),
                language.name.clone(),
                !follows_system && language.code.eq_ignore_ascii_case(&language_setting),
            )
        }))
        .collect();
        let language_problems = languages.problems.clone();
        let languages_directory = languages.directory.clone().unwrap_or_default();
        let chosen = language_options
            .iter()
            .find(|(_, _, selected)| *selected)
            .map_or_else(|| t!("settings-language-system"), |(_, label, _)| label.clone());
        let language_open = page.language_open;
        // One row of the list: the same for the languages and for the two
        // actions under them.
        let menu_row = |id: String, label: SharedString| {
            h_flex()
                .id(ElementId::Name(id.into()))
                .flex_none()
                .h(px(26.))
                .px(px(8.))
                .gap(px(8.))
                .justify_between()
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|style| style.bg(colors.ghost_element_hover))
                .child(Label::new(label).size(LabelSize::Small))
        };
        let language_control = div()
            .relative()
            .w(px(220.))
            .child(
                h_flex()
                    .id("language-picker")
                    .h(px(30.))
                    .w_full()
                    .px(px(10.))
                    .gap(px(8.))
                    .justify_between()
                    .items_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if language_open {
                        colors.border
                    } else {
                        colors.border_variant
                    })
                    .bg(colors.element_background)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.element_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(page) = &mut this.settings_page {
                            let just_closed = page
                                .language_closed_at
                                .is_some_and(|at| at.elapsed() < LANGUAGE_MENU_REOPEN_GUARD);
                            page.language_closed_at = None;
                            page.language_open = !page.language_open && !just_closed;
                            cx.notify();
                        }
                    }))
                    .child(Label::new(chosen).size(LabelSize::Small))
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .when(language_open, |this| {
                // Its top edge one pixel below the picker's bottom edge: the
                // wrapper is exactly as tall as the picker, so `top_0` plus a
                // margin of that height (and a pixel, so the two borders do
                // not meet) is flush, with no gap to guess.
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .mt(px(31.))
                        .w_full()
                        .child(
                            deferred(
                                v_flex()
                                    .id("language-menu")
                                    .w(px(220.))
                                    .p(px(4.))
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.elevated_surface_background)
                                    .shadow_lg()
                                    .occlude()
                                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                        if let Some(page) = &mut this.settings_page {
                                            page.language_open = false;
                                            page.language_closed_at = Some(Instant::now());
                                            cx.notify();
                                        }
                                    }))
                                    .children(language_options.into_iter().map(
                                        |(code, label, selected)| {
                                            menu_row(format!("language-option:{code}"), label.into())
                                                .when(selected, |this| {
                                                    this.child(
                                                        Icon::new(IconName::Check)
                                                            .size(IconSize::XSmall)
                                                            .color(Color::Accent),
                                                    )
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    settings::set(cx, "language", json!(code));
                                                    if let Some(page) = &mut this.settings_page {
                                                        page.language_open = false;
                                                    }
                                                    cx.notify();
                                                }))
                                        },
                                    ))
                                    .child(div().my(px(4.)).h(px(1.)).bg(colors.border_variant))
                                    .child(
                                        menu_row(
                                            "language-new".to_string(),
                                            t!("settings-new-language").into(),
                                        )
                                        .on_click(cx.listener({
                                            let directory = languages_directory.clone();
                                            move |this, _, _, cx| {
                                                if let Some(page) = &mut this.settings_page {
                                                    page.language_open = false;
                                                }
                                                match crate::i18n::create_language_file(&directory) {
                                                    Ok((path, code)) => {
                                                        settings::set(cx, "language", json!(code));
                                                        open_in_editor(&path);
                                                    }
                                                    Err(error) => {
                                                        this.notice = Some((
                                                            t!(
                                                                "settings-could-not-create-a-language",
                                                                error = error
                                                            ),
                                                            Color::Warning,
                                                        ));
                                                    }
                                                }
                                                cx.notify();
                                            }
                                        })),
                                    )
                                    .child(
                                        menu_row(
                                            "language-folder".to_string(),
                                            t!("settings-open-the-languages-folder").into(),
                                        )
                                        .on_click(cx.listener({
                                            let directory = languages_directory.clone();
                                            move |this, _, _, cx| {
                                                if let Some(page) = &mut this.settings_page {
                                                    page.language_open = false;
                                                }
                                                std::fs::create_dir_all(&directory).ok();
                                                platform::reveal_in_file_manager(&directory);
                                                cx.notify();
                                            }
                                        })),
                                    ),
                                )
                                .with_priority(1),
                            ),
                    )
            })
            .into_any_element();
        let language_banner = (!language_problems.is_empty()).then(|| {
            v_flex()
                .mt(px(8.))
                .gap(px(4.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(colors.warning_background)
                .children(language_problems.into_iter().map(|problem| {
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::Warning)
                                .size(IconSize::XSmall)
                                .color(Color::Warning),
                        )
                        .child(Label::new(problem).size(LabelSize::Small))
                }))
        });

        let stepper = |key: &'static str, value: f32, cx: &mut Context<Self>| {
            let step = |delta: f32| {
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    let next = (value + delta).clamp(8., 32.);
                    settings::set(cx, key, json!(next as u64));
                }
            };
            let _ = cx;
            h_flex()
                .gap(px(4.))
                .child(
                    IconButton::new(
                        ElementId::Name(format!("{key}-down").into()),
                        IconName::Dash,
                    )
                    .tooltip(Tooltip::text(t!("settings-smaller")))
                    .on_click(step(-1.)),
                )
                .child(
                    div()
                        .w(px(44.))
                        .flex()
                        .justify_center()
                        .child(Label::new(t!("settings-pixels", value = value as u64))),
                )
                .child(
                    IconButton::new(ElementId::Name(format!("{key}-up").into()), IconName::Plus)
                        .tooltip(Tooltip::text(t!("settings-larger")))
                        .on_click(step(1.)),
                )
                .into_any_element()
        };

        let field = |key: &'static str, input: &Entity<TextInput>, cx: &mut Context<Self>| {
            div()
                .w(px(220.))
                .rounded(px(6.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .key_context(SETTINGS_FIELD_CONTEXT)
                .on_action(cx.listener(move |this, _: &crate::chat::Submit, _, cx| {
                    this.commit_font_field(key, cx)
                }))
                .on_mouse_down_out(
                    cx.listener(move |this, _, _, cx| this.commit_font_field(key, cx)),
                )
                .child(input.clone())
                .into_any_element()
        };

        // Each plugin with settings gets its own group after the app's own.
        let mut plugin_rows: Vec<AnyElement> = Vec::new();
        for (name, settings) in self.plugins.read(cx).settings_sections() {
            plugin_rows.push(group(name).into_any_element());
            for setting in settings {
                let control = self.render_plugin_setting(page, &setting, &current, cx);
                plugin_rows.push(row(
                    setting.title.clone(),
                    setting.description.clone().unwrap_or_default(),
                    control,
                ));
            }
        }

        let path_label = sessions::display_path(&path);
        let header = h_flex()
            .gap(px(12.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("settings-title")),
                    )
                    .child(
                        Label::new(t!("settings-about", file = path_label))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    ),
            )
            .child(
                IconButton::new("close-settings", IconName::Close)
                    .tooltip(Tooltip::text(t!("hub-close-settings")))
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
            );

        let error_banner = error.map(|error| {
            h_flex()
                .mt(px(16.))
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(colors.error_background)
                .child(Icon::new(IconName::Warning).size(IconSize::XSmall).color(Color::Error))
                .child(
                    Label::new(format!(
                        "settings.json could not be read, the previous settings stay in effect: {error}"
                    ))
                    .size(LabelSize::Small),
                )
        });

        // The sidebar: one row per section, the selected one filled in. Zed's
        // settings page and this app's own docks use the same shape, so the
        // page reads as part of the app rather than a form bolted on.
        let sidebar = v_flex()
            .flex_none()
            .w(px(200.))
            .h_full()
            .gap(px(1.))
            .px(px(8.))
            .py(px(12.))
            .border_r_1()
            .border_color(colors.border_variant)
            .children(SettingsSection::ALL.into_iter().map(|section| {
                let selected = page.section == section;
                h_flex()
                    .id(ElementId::Name(
                        format!("settings-section:{:?}", section).into(),
                    ))
                    .flex_none()
                    .h(px(28.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(selected, |this| this.bg(colors.ghost_element_selected))
                    .when(!selected, |this| {
                        this.hover(|style| style.bg(colors.ghost_element_hover))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(page) = &mut this.settings_page {
                            page.section = section;
                            // Each section starts at its own top, not where
                            // the last one was left.
                            page.scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        }
                    }))
                    .child(
                        Icon::new(section.icon())
                            .size(IconSize::XSmall)
                            .color(if selected {
                                Color::Default
                            } else {
                                Color::Muted
                            }),
                    )
                    .child(
                        Label::new(section.title())
                            .size(LabelSize::Small)
                            .color(if selected {
                                Color::Default
                            } else {
                                Color::Muted
                            }),
                    )
            }));

        // Only the selected section's rows are built: the extensions section
        // reads the filesystem and builds a long catalog, and the other
        // sections should not pay for it.
        let mut rows: Vec<AnyElement> = Vec::new();
        match page.section {
            SettingsSection::Appearance => {
                rows.push(row(
                    t!("settings-theme").into(),
                    t!("settings-theme-about").into(),
                    theme_control,
                ));
                rows.push(row(
                    t!("settings-your-themes").into(),
                    t!("settings-your-themes-about", folder = themes_label).into(),
                    custom_control,
                ));
                rows.extend(theme_banner.map(|banner| banner.into_any_element()));
                rows.push(row(
                    t!("settings-language").into(),
                    t!("settings-language-about").into(),
                    language_control,
                ));
                rows.extend(language_banner.map(|banner| banner.into_any_element()));
            }
            SettingsSection::Fonts => {
                rows.push(row(
                    t!("settings-interface-font").into(),
                    t!("settings-interface-font-about").into(),
                    field("ui_font_family", &page.ui_font, cx),
                ));
                rows.push(row(
                    t!("settings-message-size").into(),
                    t!("settings-message-size-about").into(),
                    stepper("agent_font_size", current.agent_font_size, cx),
                ));
                rows.push(row(
                    t!("settings-code-font").into(),
                    t!("settings-code-font-about").into(),
                    field("buffer_font_family", &page.code_font, cx),
                ));
                rows.push(row(
                    t!("settings-code-size").into(),
                    t!("settings-code-size-about").into(),
                    stepper("buffer_font_size", current.buffer_font_size, cx),
                ));
            }
            SettingsSection::Plugins => {
                if plugin_rows.is_empty() {
                    rows.push(
                        v_flex()
                            .py(px(16.))
                            .gap(px(4.))
                            .child(Label::new(t!("settings-plugins-empty")))
                            .child(
                                Label::new(t!("settings-plugins-empty-about"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                            )
                            .into_any_element(),
                    );
                } else {
                    rows.extend(plugin_rows);
                }
            }
            SettingsSection::Extensions => {
                rows.extend(self.render_extensions(page, &row, cx));
            }
            SettingsSection::About => {
                rows.push(row(
                    t!("settings-file").into(),
                    t!("settings-about", file = path_label).into(),
                    Button::new("open-settings-file", t!("settings-open-settings-json"))
                        .icon(IconName::File)
                        .style(ButtonStyle::Filled)
                        .on_click({
                            let path = path.clone();
                            move |_, _, _| open_in_editor(&path)
                        })
                        .into_any_element(),
                ));
                rows.push(row(
                    t!("settings-themes-folder").into(),
                    t!("settings-themes-folder-about", folder = themes_label).into(),
                    Button::new("open-themes-folder-about", t!("settings-open-folder"))
                        .icon(IconName::FolderOpen)
                        .on_click({
                            let directory = settings::themes_directory();
                            move |_, _, _| {
                                std::fs::create_dir_all(&directory).ok();
                                platform::reveal_in_file_manager(&directory);
                            }
                        })
                        .into_any_element(),
                ));
                rows.push(row(
                    "Pi GPUI".into(),
                    t!("settings-version-about").into(),
                    Label::new(env!("CARGO_PKG_VERSION"))
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ));
                rows.push(row(
                    "octet".into(),
                    t!("settings-agent-about").into(),
                    Label::new(crate::octet::VERSION)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ));
            }
        }

        // The rows scroll on their own, so the sidebar and the header stay put
        // while a long section (the extension catalog) moves under them.
        let body = div()
            .id("settings-body")
            .flex_1()
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .child(
                v_flex()
                    .flex_none()
                    .w_full()
                    .max_w(px(720.))
                    .px(px(32.))
                    .py(px(24.))
                    .child(
                        v_flex()
                            .pb(px(4.))
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .line_height(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(page.section.title()),
                            )
                            .child(
                                Label::new(page.section.description())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .children(rows),
            );

        v_flex()
            .flex_1()
            .h_full()
            .min_h(px(0.))
            .child(
                v_flex()
                    .flex_none()
                    .w_full()
                    .px(px(32.))
                    .pt(px(28.))
                    .pb(px(16.))
                    .child(header)
                    .children(error_banner),
            )
            .child(h_flex().flex_1().min_h(px(0.)).items_start().child(sidebar).child(body))
            .into_any_element()
    }

    /// A short name for an action, for the output heading.
    fn action_label(action: &crate::octet::extensions::Action) -> String {
        use crate::octet::extensions::Action;
        match action {
            Action::InstallAll => "Install all".to_string(),
            Action::Install(id) => format!("Install {id}"),
            Action::InstallArchive(_) => "Install archive".to_string(),
            Action::Update(id) => format!("Update {id}"),
            Action::Remove(id) => format!("Remove {id}"),
        }
    }

    /// octet's extension bundles: what is installed, what can be installed, and
    /// the output of the last action.
    ///
    /// The installer runs in this process (src/octet/extensions.rs): octet's
    /// own is private to its binary, but every check it makes is a public
    /// `octet-agent` API, so the same rules and the same on-disk result are
    /// rebuilt here. See `docs/OCTET_BACKEND.md#extension-packages`.
    fn render_extensions(
        &self,
        page: &SettingsPage,
        row: &dyn Fn(SharedString, SharedString, AnyElement) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = cx.theme().colors.clone();
        let extensions = &page.extensions;
        let running = extensions.running.is_some();
        let installed = extensions.installed.as_deref().unwrap_or_default();
        let installed_ids: Vec<&str> = installed.iter().map(|entry| entry.id.as_str()).collect();

        use crate::octet::extensions::Action;

        let control = |label: SharedString, id: String, enabled: bool, action: Action| {
            let button = Button::new(ElementId::Name(id.into()), label).size(ButtonSize::Compact);
            let button = if enabled {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    this.run_extension_action(action.clone(), cx)
                }))
            } else {
                button.disabled(true)
            };
            button.into_any_element()
        };

        // Idle, the button says what it does: read the list again. The loading
        // glyph belongs to a read that is running, and only while it runs.
        let refresh = IconButton::new("extensions-refresh", IconName::Refresh)
            .size(ButtonSize::Compact)
            .loading(extensions.reading)
            .tooltip(Tooltip::text("Read the installed extensions again"))
            .on_click(cx.listener(|this, _, _, cx| this.read_extensions(cx)));
        let mut rows: Vec<AnyElement> = vec![
            h_flex()
                .pt(px(24.))
                .pb(px(4.))
                .gap(px(6.))
                .child(
                    Label::new("Extensions (octet)")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .weight(FontWeight::MEDIUM),
                )
                .child(div().flex_1())
                .child(refresh)
                .into_any_element(),
        ];

        // Pi extensions come first, for the same reason the action in flight
        // does: the field is the row the reader came for, and the bundle
        // catalog below it is long enough to push it off screen. They are a
        // separate group because they are a separate thing - the adapter
        // mirrors pi's own setup, so the field installs through pi's package
        // manager and the list is what pi recorded there. This app never
        // writes pi's settings itself.
        if installed_ids.contains(&PI_COMPAT_BUNDLE) {
            let busy = running || extensions.pi_running.is_some();
            rows.push(
                h_flex()
                    .pt(px(16.))
                    .pb(px(4.))
                    .gap(px(6.))
                    .child(
                        Label::new("Pi extensions")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .weight(FontWeight::MEDIUM),
                    )
                    .child(div().flex_1())
                    .into_any_element(),
            );
            if let Some(input) = &extensions.pi_input {
                let field = div()
                    .w(px(260.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .key_context(SETTINGS_FIELD_CONTEXT)
                    .on_action(cx.listener(|this, _: &crate::chat::Submit, _, cx| {
                        this.install_pi_extension(cx)
                    }))
                    .child(input.clone());
                let install = Button::new("pi-extension-install", "Install")
                    .size(ButtonSize::Compact)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.install_pi_extension(cx)));
                let description = if extensions.pi_available {
                    "npm:package, git:github.com/you/ext, or a path. `pi install` puts it in pi's settings, which octet-pi-compat mirrors."
                } else {
                    "pi is not on PATH: install pi, or start the app from a shell that has it."
                };
                rows.push(row(
                    "Install a pi extension".into(),
                    description.into(),
                    h_flex()
                        .gap(px(6.))
                        .child(field)
                        .child(install)
                        .into_any_element(),
                ));
            }
            if let Some(action) = &extensions.pi_running {
                rows.push(
                    h_flex()
                        .gap(px(8.))
                        .py(px(8.))
                        .px(px(8.))
                        .mb(px(4.))
                        .rounded(px(6.))
                        .bg(colors.ghost_element_selected)
                        .child(Spinner::new().size(IconSize::XSmall).color(Color::Accent))
                        .child(Label::new(action.clone()).size(LabelSize::Small))
                        .into_any_element(),
                );
            }
            if let Some((label, output)) = &extensions.pi_last {
                rows.push(Self::render_output(
                    "pi-extension-output",
                    label,
                    output,
                    &extensions.pi_output_scroll,
                    &colors,
                ));
            }
            for entry in extensions.pi_installed.as_deref().unwrap_or_default() {
                let source = entry.source.clone();
                let id = source.clone();
                let remove = Button::new(
                    ElementId::Name(format!("pi-extension-remove:{source}").into()),
                    "Remove",
                )
                .size(ButtonSize::Compact)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_pi_extension(id.clone(), cx)
                }));
                rows.push(row(
                    source.into(),
                    "Installed in pi's settings.".into(),
                    remove.into_any_element(),
                ));
            }
        }

        // The action in flight goes first, right under the heading: it is the
        // one row the reader has to see, and the catalog below it is long
        // enough to push a trailing row off screen.
        if let Some(action) = &extensions.running {
            rows.push(
                h_flex()
                    .gap(px(8.))
                    .py(px(8.))
                    .px(px(8.))
                    .mb(px(4.))
                    .rounded(px(6.))
                    .bg(colors.ghost_element_selected)
                    .child(Spinner::new().size(IconSize::XSmall).color(Color::Accent))
                    .child(Label::new(action.describe()).size(LabelSize::Small))
                    .when(action.downloads(), |this| {
                        this.child(
                            Label::new("downloading from octet's GitHub release")
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                    })
                    .into_any_element(),
            );
        }

        if extensions.last.is_none() && extensions.installed.is_none() {
            rows.push(
                h_flex()
                    .gap(px(6.))
                    .py(px(10.))
                    .child(Spinner::new().size(IconSize::XSmall))
                    .child(
                        LoadingLabel::new("Reading the installed extensions…")
                            .size(LabelSize::Small),
                    )
                    .into_any_element(),
            );
        }

        // What is installed, with the actions that apply to one.
        for entry in installed {
            let remove = control(
                t!("piup-remove").into(),
                format!("extension-remove:{}", entry.id),
                !running,
                Action::Remove(entry.id.clone()),
            );
            // An official bundle is released once per octet version and pins
            // that version exactly (`requires_octet = "=0.10.9"`), so the only
            // thing an update could bring is a bundle for a different octet -
            // which this build refuses to load anyway. A bundle this build
            // accepts is therefore already the newest one, and Update would
            // download the identical bytes.
            let up_to_date = entry.requires_octet == format!("={}", crate::octet::VERSION);
            let update = (!up_to_date).then(|| {
                control(
                    t!("piup-update").into(),
                    format!("extension-update:{}", entry.id),
                    !running,
                    Action::Update(entry.id.clone()),
                )
            });
            rows.push(
                h_flex()
                    .gap(px(24.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(colors.border_variant)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(160.))
                            .gap(px(2.))
                            .child(Label::new(entry.id.clone()))
                            .child(
                                Label::new(format!(
                                    "{} · needs octet {} · {}",
                                    entry.version, entry.requires_octet, entry.source
                                ))
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .when(up_to_date, |this| {
                                this.child(
                                    Label::new("Up to date")
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder),
                                )
                            })
                            .children(update)
                            .child(remove),
                    )
                    .into_any_element(),
            );
        }

        // What can be installed: the catalog octet compiles in, minus what is
        // already there.
        for official in crate::octet::extensions::official() {
            if installed_ids.contains(&official.id) {
                continue;
            }
            rows.push(row(
                official.id.into(),
                official.summary.into(),
                control(
                    t!("piup-install").into(),
                    format!("extension-install:{}", official.id),
                    !running,
                    Action::Install(official.id.to_string()),
                ),
            ));
        }

        // Install-all, and the archive route that needs no network.
        let archive = extensions.archive.clone();
        let archive_label = archive
            .as_ref()
            .map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            })
            .unwrap_or_else(|| "Choose archive…".to_string());
        let chosen = archive.clone();
        let pick = Button::new("extension-pick-archive", archive_label)
            .size(ButtonSize::Compact)
            .on_click(cx.listener(|this, _, _, cx| this.pick_extension_archive(cx)));
        let install = match chosen {
            Some(path) => Button::new("extension-install-archive", "Install")
                .size(ButtonSize::Compact)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.run_extension_action(Action::InstallArchive(path.clone()), cx)
                })),
            None => Button::new("extension-install-archive", "Install")
                .size(ButtonSize::Compact)
                .disabled(true),
        };
        let mut archive_control = h_flex().gap(px(6.)).child(pick).child(install);
        if archive.is_some() {
            archive_control = archive_control.child(
                Button::new("extension-clear-archive", "Clear")
                    .size(ButtonSize::Compact)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(page) = &mut this.settings_page {
                            page.extensions.archive = None;
                            cx.notify();
                        }
                    })),
            );
        }
        rows.push(row(
            "Install from an archive".into(),
            "A local release archive, `octet extension install --path`. Needs no network.".into(),
            archive_control.into_any_element(),
        ));
        rows.push(row(
            "Install everything".into(),
            "Install every official extension that is not installed yet. Downloads from octet's GitHub release.".into(),
            control(
                t!("piup-install-all").into(),
                "extension-install-all".into(),
                !running,
                Action::InstallAll,
            ),
        ));

        // The action in flight, or the last one's output.
        if let Some((label, output)) = &extensions.last {
            rows.push(Self::render_output(
                "extension-output",
                label,
                output,
                &extensions.output_scroll,
                &colors,
            ));
        }

        rows
    }

    /// What an action printed: its name, how it ended, the command line, and
    /// the output itself. The same block for octet's actions and pi's.
    fn render_output(
        id: &'static str,
        label: &str,
        output: &crate::octet::extensions::Output,
        scroll: &gpui::ScrollHandle,
        colors: &crate::ui::ThemeColors,
    ) -> AnyElement {
        let ok = output.succeeded();
        let text = output.text();
        v_flex()
            .gap(px(6.))
            .py(px(12.))
            .border_t_1()
            .border_color(colors.border_variant)
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        Icon::new(if ok {
                            IconName::Check
                        } else {
                            IconName::Warning
                        })
                        .size(IconSize::XSmall)
                        .color(if ok { Color::Success } else { Color::Error }),
                    )
                    .child(
                        Label::new(if ok {
                            format!("{label}: done")
                        } else {
                            format!("{label}: failed")
                        })
                        .size(LabelSize::Small),
                    )
                    .child(div().flex_1())
                    .child(
                        Label::new(output.command.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                            .truncate(),
                    ),
            )
            .child(
                div()
                    .id(id)
                    .max_h(px(180.))
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .bg(colors.editor_background)
                    .child(
                        Label::new(if text.is_empty() {
                            t!("log-no-output").to_string()
                        } else {
                            text
                        })
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                    ),
            )
            .into_any_element()
    }

    /// Reads what octet has installed, and what pi has, on a background task:
    /// both touch the filesystem, and finding `pi` can start a login shell, so
    /// none of it belongs in a render.
    fn read_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.settings_page.as_mut() else {
            return;
        };
        // A second read is allowed - an install finishing right after a click
        // needs a fresh list - but only the newest one may answer.
        let seq = page.extensions.read_seq + 1;
        page.extensions.read_seq = seq;
        page.extensions.reading = true;
        cx.notify();
        let started = Instant::now();
        let read = cx.background_spawn(async {
            (
                crate::octet::extensions::installed(),
                crate::octet::pi_extensions::installed(),
                crate::octet::pi_extensions::executable(),
            )
        });
        cx.spawn(async move |this, cx| {
            let (installed, pi_installed, pi) = read.await;
            // The list lands as soon as it is known: a read that found
            // something new must not wait on the button's spin.
            this.update(cx, |this, cx| {
                if let Some(page) = &mut this.settings_page
                    && page.extensions.read_seq == seq
                {
                    page.extensions.installed = Some(installed);
                    page.extensions.pi_installed = Some(pi_installed);
                    page.extensions.pi_available = pi.is_some();
                    cx.notify();
                }
            })
            .ok();
            // Reading a few directories finishes inside a frame, and a spinner
            // that never paints is a click with no answer. Hold the spin for a
            // moment the eye can catch.
            let remaining = MIN_READ_SPIN.saturating_sub(started.elapsed());
            if !remaining.is_zero() {
                cx.background_executor().timer(remaining).await;
            }
            this.update(cx, |this, cx| {
                if let Some(page) = &mut this.settings_page
                    && page.extensions.read_seq == seq
                {
                    page.extensions.reading = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Runs one extension action, then re-reads the list: an install changes
    /// it, a failed one may have left a directory behind, and the install
    /// record is the only truth about both.
    fn run_extension_action(
        &mut self,
        action: crate::octet::extensions::Action,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &mut self.settings_page else {
            return;
        };
        // One at a time: two installs share octet's package lock, and a
        // window that starts both would look stuck behind the second.
        if page.extensions.running.is_some() {
            return;
        }
        page.extensions.running = Some(action.clone());
        cx.notify();
        let task = cx.background_spawn({
            let action = action.clone();
            async move { crate::octet::extensions::run(&action) }
        });
        let handle = cx.spawn(async move |this, cx| {
            let output = task.await;
            this.update(cx, |this, cx| {
                if let Some(page) = &mut this.settings_page {
                    page.extensions.running = None;
                    page.extensions.last = Some((Self::action_label(&action).into(), output));
                    page.extensions.task = None;
                }
                this.read_extensions(cx);
                cx.notify();
            })
            .ok();
        });
        if let Some(page) = &mut self.settings_page {
            page.extensions.task = Some(handle);
        }
    }

    /// Installs the pi extension typed into the Pi extensions field.
    ///
    /// pi owns that file layout - npm sources, git sources and local paths all
    /// end up in its agent directory - so the field runs `pi install` instead
    /// of writing pi's settings behind its back.
    fn install_pi_extension(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.settings_page else {
            return;
        };
        let Some(input) = &page.extensions.pi_input else {
            return;
        };
        let source = input.read(cx).text().trim().to_string();
        if source.is_empty() {
            return;
        }
        self.run_pi_action(
            format!("pi install {source}"),
            format!("Installing {source}…"),
            move || crate::octet::pi_extensions::install(&source),
            cx,
        );
    }

    /// Removes one pi extension: `pi remove <source>`.
    fn remove_pi_extension(&mut self, source: String, cx: &mut Context<Self>) {
        self.run_pi_action(
            format!("pi remove {source}"),
            format!("Removing {source}…"),
            move || crate::octet::pi_extensions::remove(&source),
            cx,
        );
    }

    /// One pi action on a background task, then a re-read: pi's settings are
    /// the truth about what is installed, exactly as octet's record is for a
    /// bundle.
    fn run_pi_action(
        &mut self,
        label: String,
        busy: String,
        action: impl FnOnce() -> crate::octet::extensions::Output + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &mut self.settings_page else {
            return;
        };
        // One at a time: pi takes a package lock too, and two installs in
        // parallel would look stuck behind each other.
        if page.extensions.pi_running.is_some() || page.extensions.running.is_some() {
            return;
        }
        page.extensions.pi_running = Some(busy.into());
        cx.notify();
        let task = cx.background_spawn(async move { action() });
        cx.spawn(async move |this, cx| {
            let output = task.await;
            this.update(cx, |this, cx| {
                if let Some(page) = &mut this.settings_page {
                    page.extensions.pi_running = None;
                    page.extensions.pi_last = Some((label.into(), output));
                }
                this.read_extensions(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Picks a local release archive for `octet extension install --path`.
    fn pick_extension_archive(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        let picker = platform::pick_file(t!("extensions-choose-archive"));
        #[cfg(not(target_os = "macos"))]
        let picker = {
            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(t!("extensions-choose-archive")),
            });
            async move {
                match paths.await {
                    Ok(Ok(paths)) => Ok(paths),
                    Ok(Err(error)) => Err(error.to_string()),
                    Err(_) => Ok(None),
                }
            }
        };
        cx.spawn(async move |this, cx| {
            let selection = picker.await;
            this.update(cx, |this, cx| {
                if let (Ok(Some(paths)), Some(page)) = (selection, &mut this.settings_page)
                    && let Some(path) = paths.into_iter().next()
                {
                    page.extensions.archive = Some(path);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The control of one plugin setting: a switch, choices, or a field.
    fn render_plugin_setting(
        &self,
        page: &SettingsPage,
        setting: &PluginSetting,
        current: &Settings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let key = setting.full_key();
        let value = setting.value(current);
        match &setting.kind {
            SettingKind::Boolean => {
                let on = value.as_bool().unwrap_or(false);
                div()
                    .id(ElementId::Name(format!("plugin-setting:{key}").into()))
                    .w(px(34.))
                    .h(px(20.))
                    .p(px(2.))
                    .flex()
                    .items_center()
                    .when(on, |this| this.justify_end())
                    .rounded_full()
                    .border_1()
                    .cursor_pointer()
                    .map(|this| {
                        if on {
                            this.bg(colors.text_accent).border_color(colors.text_accent)
                        } else {
                            this.bg(colors.element_background)
                                .border_color(colors.border)
                        }
                    })
                    .child(div().size(px(14.)).rounded_full().bg(if on {
                        colors.editor_background
                    } else {
                        colors.icon_muted
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        settings::set(cx, &key, json!(!on));
                    }))
                    .into_any_element()
            }
            SettingKind::Select(options) => h_flex()
                .p(px(2.))
                .gap(px(2.))
                .rounded(px(7.))
                .border_1()
                .border_color(colors.border_variant)
                .bg(colors.element_background)
                .children(options.iter().enumerate().map(|(index, (option, label))| {
                    let selected = *option == value;
                    let key = key.clone();
                    let option = option.clone();
                    div()
                        .id(ElementId::Name(
                            format!("plugin-setting:{key}:{index}").into(),
                        ))
                        .h(px(24.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .border_1()
                        .cursor_pointer()
                        .when(selected, |this| {
                            this.bg(colors.elevated_surface_background)
                                .border_color(colors.border)
                        })
                        .when(!selected, |this| {
                            this.border_color(gpui::transparent_black())
                                .hover(|style| style.bg(colors.ghost_element_hover))
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            settings::set(cx, &key, option.clone());
                        }))
                        .child(Label::new(label.clone()).size(LabelSize::Small).color(
                            if selected {
                                Color::Default
                            } else {
                                Color::Muted
                            },
                        ))
                }))
                .into_any_element(),
            SettingKind::Text { .. } | SettingKind::Number { .. } => {
                let Some(input) = page.plugin_fields.get(&key) else {
                    return div().into_any_element();
                };
                let width = if matches!(setting.kind, SettingKind::Number { .. }) {
                    px(100.)
                } else {
                    px(220.)
                };
                let submit_key = key.clone();
                div()
                    .w(width)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .key_context(SETTINGS_FIELD_CONTEXT)
                    .on_action(cx.listener(move |this, _: &crate::chat::Submit, _, cx| {
                        this.commit_plugin_field(&submit_key, cx)
                    }))
                    .on_mouse_down_out(
                        cx.listener(move |this, _, _, cx| this.commit_plugin_field(&key, cx)),
                    )
                    .child(input.clone())
                    .into_any_element()
            }
        }
    }

    /// The footer's agent line: the backend is this binary, so the version is
    /// the crate's.
    fn render_pi_version(&self) -> AnyElement {
        h_flex()
            .id("pi-version")
            .gap(px(6.))
            .child(Indicator::dot(Color::Success))
            .child(
                Label::new(format!("{} {}", agent_label(), crate::octet::VERSION))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .into_any_element()
    }


    fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors.clone();
        let is_active = window.is_window_active();
        let text_color = if is_active {
            Color::Default
        } else {
            Color::Muted
        };

        let (breadcrumb, status) = match &self.active_chat {
            Some(chat) => {
                let chat = chat.read(cx);
                let workspace = chat.workspace();
                let workspace_name = workspace
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| workspace.display().to_string());
                let breadcrumb = h_flex()
                    .id("title-breadcrumb")
                    .gap(px(6.))
                    .min_w(px(0.))
                    .tooltip(Tooltip::text(sessions::display_path(workspace)))
                    .child(
                        Icon::new(IconName::Folder)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        div().flex_none().child(
                            Label::new(workspace_name)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .child(
                        div().min_w(px(0.)).child(
                            Label::new(chat.title())
                                .size(LabelSize::Small)
                                .weight(FontWeight::MEDIUM)
                                .color(text_color)
                                .truncate(),
                        ),
                    )
                    .into_any_element();
                let status = match chat.status() {
                    ChatStatus::Busy => h_flex()
                        .gap(px(6.))
                        .child(Spinner::new().size(IconSize::XSmall).color(Color::Accent))
                        .child(LoadingLabel::new(t!("titlebar-working")).size(LabelSize::Small)),
                    ChatStatus::Ready => h_flex()
                        .gap(px(6.))
                        .child(Indicator::dot(Color::Success))
                        .child(
                            Label::new(t!("login-ready"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    ChatStatus::Stopped => h_flex()
                        .gap(px(6.))
                        .child(Indicator::dot(Color::Error))
                        .child(
                            Label::new(t!("titlebar-stopped"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                };
                (breadcrumb, Some(status))
            }
            None => (
                Label::new("Pi GPUI")
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .into_any_element(),
                None,
            ),
        };
        let page_title = if self.settings_page.is_some() {
            Some(t!("settings-title"))
        } else if self.search_open {
            Some(t!("titlebar-search"))
        } else {
            None
        };
        let (breadcrumb, status) = if let Some(title) = page_title {
            (
                Label::new(title)
                    .size(LabelSize::Small)
                    .weight(FontWeight::MEDIUM)
                    .color(text_color)
                    .into_any_element(),
                None,
            )
        } else {
            (breadcrumb, status)
        };

        let plugin_statuses: Vec<AnyElement> = self
            .plugins
            .read(cx)
            .statuses()
            .iter()
            .map(|status| {
                let indicator = if status.busy {
                    Spinner::new()
                        .size(IconSize::XSmall)
                        .color(status.color)
                        .into_any_element()
                } else {
                    Indicator::dot(status.color).into_any_element()
                };
                let label = if status.busy {
                    LoadingLabel::new(status.text.clone())
                        .size(LabelSize::Small)
                        .color(status.color)
                        .into_any_element()
                } else {
                    Label::new(status.text.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                };
                h_flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(indicator)
                    .child(label)
                    .into_any_element()
            })
            .collect();

        let corners = crate::window_frame::content_corners(window);
        h_flex()
            .id("title-bar")
            .flex_none()
            .w_full()
            .h(px(TITLE_BAR_HEIGHT))
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .bg(if is_active {
                colors.title_bar_background
            } else {
                colors.title_bar_inactive_background
            })
            .border_b_1()
            .border_color(colors.border_variant)
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.title_bar_drag_pending = event.click_count == 1;
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.title_bar_drag_pending = false),
            )
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, window, _| {
                if std::mem::take(&mut this.title_bar_drag_pending) {
                    platform::start_window_drag(window);
                }
            }))
            // Double-click follows the user's macOS setting (zoom or minimize);
            // on Linux it maximizes, and a right click opens the window menu.
            .on_click(|event, window, _| {
                if event.click_count() >= 2 {
                    if cfg!(target_os = "macos") {
                        window.titlebar_double_click();
                    } else {
                        window.zoom_window();
                    }
                }
            })
            .when(!cfg!(target_os = "macos"), |this| {
                this.on_mouse_down(MouseButton::Right, |event, window, _| {
                    window.show_window_menu(event.position)
                })
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    // The breadcrumb starts right after the traffic lights,
                    // which are hidden in full screen (and absent on Linux).
                    .pl(px(
                        if window.is_fullscreen() || !cfg!(target_os = "macos") {
                            12.
                        } else {
                            TRAFFIC_LIGHT_PADDING
                        },
                    ))
                    .pr(px(10.))
                    .gap(px(12.))
                    .children(self.render_dock_toggle(DockSide::Left, cx))
                    .child(div().flex_1().min_w(px(0.)).flex().child(breadcrumb))
                    .children(plugin_statuses)
                    .children(status)
                    .children(self.render_update_chip(cx))
                    .when(
                        !self.workspaces.iter().all(|entry| entry.chats.is_empty()),
                        |this| {
                            this.child(
                                IconButton::new("reload-sessions", IconName::Refresh)
                                    .loading(self.reloading_sessions)
                                    .tooltip(Tooltip::with_keys("Reload all open sessions", "⌘⇧R"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reload_sessions(&ReloadSessions, window, cx)
                                    })),
                            )
                        },
                    )
                    .when_some(self.active_chat.clone(), |this, chat| {
                        this.child(
                            IconButton::new("session-tree", IconName::ListTree)
                                .tooltip(Tooltip::with_keys(t!("chat-session-tree"), "⌘⇧T"))
                                .on_click(move |_, window, cx| {
                                    chat.update(cx, |chat, cx| chat.toggle_tree(window, cx))
                                }),
                        )
                    })
                    .child({
                        let expanded = cx.global::<DetailsExpanded>().expanded;
                        IconButton::new(
                            "toggle-details",
                            if expanded {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            },
                        )
                        .tooltip(Tooltip::with_keys(
                            if expanded {
                                t!("titlebar-collapse-step-details")
                            } else {
                                t!("titlebar-expand-step-details")
                            },
                            "⌘⇧E",
                        ))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_details(&ToggleDetails, window, cx)
                        }))
                    })
                    .children(self.render_dock_toggle(DockSide::Right, cx))
                    .when(!cfg!(target_os = "macos"), |this| {
                        this.child(
                            IconButton::new("app-menu", IconName::Ellipsis)
                                .toggle_state(self.app_menu.is_some())
                                .tooltip(Tooltip::text(t!("titlebar-settings-and-more")))
                                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                    // Below the button, right edges roughly aligned.
                                    let click = event.position();
                                    this.app_menu =
                                        Some(point(click.x + px(14.), click.y + px(18.)));
                                    cx.notify();
                                })),
                        )
                    })
                    .children(render_window_controls(window)),
            )
    }

    /// Title bar button for a dock, hidden while the dock holds no panels.
    fn render_dock_toggle(&self, side: DockSide, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dock = self.docks.dock(side);
        if dock.panels.is_empty() {
            return None;
        }
        let (id, icon, title, keys) = match side {
            DockSide::Left => (
                "toggle-left-dock",
                IconName::PanelLeft,
                t!("titlebar-left-panel"),
                "⌘B",
            ),
            DockSide::Right => (
                "toggle-right-dock",
                IconName::PanelRight,
                t!("titlebar-right-panel"),
                "⌘R",
            ),
        };
        Some(
            IconButton::new(id, icon)
                .toggle_state(dock.open)
                .tooltip(Tooltip::with_keys(title, keys))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let open = !this.docks.dock(side).open;
                    this.set_dock_open(side, open, cx);
                }))
                .into_any_element(),
        )
    }

    /// Zed-style: quiet while downloading, a button once the update is ready.
    fn render_update_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match AutoUpdater::global(cx).read(cx).status().clone() {
            UpdateStatus::Downloading(version) => Some(
                h_flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(Spinner::new().size(IconSize::XSmall).color(Color::Muted))
                    .child(
                        Label::new(t!("titlebar-downloading", version = version))
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            ),
            UpdateStatus::Ready(version) => Some(
                Button::new("restart-to-update", t!("titlebar-restart-to-update"))
                    .icon(IconName::Refresh)
                    .style(ButtonStyle::Tinted(TintColor::Accent))
                    .tooltip(Tooltip::text(t!("titlebar-downloaded", version = version)))
                    .on_click(cx.listener(|this, _, window, cx| this.restart_to_update(window, cx)))
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    fn render_placeholder(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let no_workspaces = self.workspaces.is_empty();
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(
                Icon::new(if no_workspaces {
                    IconName::Folder
                } else {
                    IconName::Message
                })
                .size(IconSize::Large)
                .color(Color::Placeholder),
            )
            .child(
                Label::new(if no_workspaces {
                    t!("hub-empty-no-projects")
                } else {
                    t!("hub-empty-no-session")
                })
                .color(Color::Muted),
            )
            .child(if no_workspaces {
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("placeholder-add-workspace", t!("hub-add-project"))
                            .icon(IconName::Plus)
                            .style(ButtonStyle::Filled)
                            .size(ButtonSize::Medium)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prompt_add_workspace(&AddWorkspace, window, cx)
                            })),
                    )
                    .child(KeyHint::new("⌘O"))
            } else {
                h_flex()
                    .gap(px(6.))
                    .child(
                        Label::new(t!("chat-new-session"))
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .child(KeyHint::new("⌘N"))
            })
    }
}

impl Focusable for HubView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for HubView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let corners = crate::window_frame::content_corners(window);
        if std::mem::take(&mut self.focus_active_chat) {
            match &self.active_chat {
                Some(chat) => window.focus(&chat.read(cx).composer_focus_handle(cx), cx),
                // Keep hub shortcuts (⌘N, ⌘1…) working without a chat.
                None => window.focus(&self.focus_handle, cx),
            }
        }

        // Panels follow the active session, wherever it was switched.
        let active_id = self.active_chat.as_ref().map(|chat| chat.entity_id());
        if self.panels_follow != active_id {
            self.panels_follow = active_id;
            cx.defer_in(window, |this, _, cx| this.refresh_visible_panels(cx));
        }
        let colors = cx.theme().colors.clone();
        self.animation.set_active(self.sidebar_is_animating(cx), cx);

        let notice = self.notice.clone().map(|(message, color)| {
            let (icon, background, border) = match color {
                Color::Error => (IconName::Warning, colors.error_background, colors.error),
                Color::Warning => (IconName::Warning, colors.warning_background, colors.warning),
                _ => (IconName::Info, colors.info_background, colors.info),
            };
            h_flex()
                .flex_none()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .bg(background)
                .border_b_1()
                .border_color(border.opacity(0.3))
                .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                .child(
                    div()
                        .flex_1()
                        .child(Label::new(message).size(LabelSize::Small)),
                )
                .child(
                    IconButton::new("dismiss-notice", IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text(t!("titlebar-dismiss")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                )
        });

        // Cached: sidebar ticks and hub updates reuse the chat's last frame
        // unless the chat itself was notified.
        let search_page = if self.settings_page.is_none() && self.search_open {
            self.render_search_page(cx)
        } else {
            None
        };
        let main = if let Some(page) = &self.settings_page {
            self.render_settings_page(page, cx)
        } else if let Some(search_page) = search_page {
            search_page
        } else {
            match &self.active_chat {
                Some(chat) => div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(
                        AnyView::from(chat.clone()).cached(StyleRefinement::default().size_full()),
                    )
                    .into_any_element(),
                None => self.render_placeholder(cx).into_any_element(),
            }
        };

        let content = v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::prompt_add_workspace))
            .on_action(cx.listener(Self::new_chat))
            .on_action(cx.listener(Self::close_active_chat))
            .on_action(cx.listener(Self::run_plugin_command))
            .on_action(cx.listener(Self::toggle_details))
            .on_action(cx.listener(Self::select_session))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_session_search))
            .on_action(cx.listener(Self::toggle_left_dock))
            .on_action(cx.listener(Self::toggle_right_dock))
            .on_action(cx.listener(Self::toggle_files))
            .on_action(cx.listener(Self::toggle_changes))
            .on_action(cx.listener(Self::reload_sessions))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let Some(side) = this.resizing_dock else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.resizing_dock = None;
                    this.save(cx);
                    return;
                }
                let x = f32::from(event.position.x);
                let width = match side {
                    DockSide::Left => x,
                    DockSide::Right => f32::from(window.viewport_size().width) - x,
                };
                this.docks.dock_mut(side).width = width.clamp(side.min_width(), side.max_width());
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_dock.take().is_some() {
                        this.save(cx);
                    }
                }),
            )
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                // ⌘ on macOS, Ctrl elsewhere, and nothing else held.
                let modifiers = &event.modifiers;
                let other = if cfg!(target_os = "macos") {
                    modifiers.control
                } else {
                    modifiers.platform
                };
                let held = modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt && !other;
                if held != this.command_held {
                    this.command_held = held;
                    cx.notify();
                }
            }))
            .size_full()
            .font_family(crate::settings::Settings::get(cx).ui_font_family.clone())
            .bg(colors.editor_background)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .text_color(colors.text)
            .text_size(px(14.))
            .line_height(px(21.))
            .child(self.render_title_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .children(self.render_dock(DockSide::Left, corners, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            // Without this the page cannot shrink, so its own
                            // scroll never has an overflow to scroll.
                            .min_h(px(0.))
                            .h_full()
                            .children(self.render_tab_bar(cx))
                            .children(notice)
                            .child(main),
                    )
                    .children(self.render_dock(DockSide::Right, corners, cx)),
            )
            .children(
                self.session_menu
                    .as_ref()
                    .map(|menu| self.render_session_menu(menu, cx)),
            )
            .children(
                self.panel_menu
                    .as_ref()
                    .map(|menu| self.render_panel_menu(menu, cx)),
            )
            .children(
                self.app_menu
                    .map(|position| self.render_app_menu(position, cx)),
            );
        crate::window_frame::decorate(content, window, cx)
    }
}

/// Minimize, maximize and close, when the app draws its own frame (Linux
/// without server-side decorations). The window manager draws them otherwise.
fn render_window_controls(window: &Window) -> Option<AnyElement> {
    if !matches!(
        window.window_decorations(),
        gpui::Decorations::Client { .. }
    ) {
        return None;
    }
    let controls = window.window_controls();
    let maximized = window.is_maximized();
    Some(
        h_flex()
            .flex_none()
            .gap(px(4.))
            .ml(px(4.))
            .when(controls.minimize, |this| {
                this.child(
                    IconButton::new("window-minimize", IconName::Dash)
                        .tooltip(Tooltip::text(t!("titlebar-minimize")))
                        .on_click(|_, window, _| window.minimize_window()),
                )
            })
            .when(controls.maximize, |this| {
                this.child(
                    IconButton::new(
                        "window-maximize",
                        if maximized {
                            IconName::Restore
                        } else {
                            IconName::Maximize
                        },
                    )
                    .tooltip(Tooltip::text(if maximized {
                        t!("titlebar-restore")
                    } else {
                        t!("titlebar-maximize")
                    }))
                    .on_click(|_, window, _| window.zoom_window()),
                )
            })
            .child(
                IconButton::new("window-close", IconName::Close)
                    .tooltip(Tooltip::text(t!("login-close")))
                    .on_click(|_, window, _| window.remove_window()),
            )
            .into_any_element(),
    )
}

struct PanelMenu {
    kind: PanelKind,
    position: Point<Pixels>,
}

fn load_docks(path: &Path) -> Docks {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map(|state| Docks::from_json(&state["docks"]))
        .unwrap_or_default()
}

/// `state.json` in the app data directory. App data lives apart from pi's own
/// files, as the principles require.
fn state_file_path() -> Option<PathBuf> {
    Some(sessions::app_data_directory()?.join("state.json"))
}

fn load_state(path: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let state: Value = match serde_json::from_slice(&bytes) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("pi-gpui: ignoring unreadable {}: {error}", path.display());
            return Vec::new();
        }
    };
    state["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|workspace| {
            let path = PathBuf::from(workspace["path"].as_str()?);
            Some((path, workspace["expanded"].as_bool().unwrap_or(true)))
        })
        .collect()
}

fn load_hidden_sessions(path: &Path) -> HashSet<PathBuf> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|state| {
            state["hiddenSessions"].as_array().map(|paths| {
                paths
                    .iter()
                    .filter_map(|path| path.as_str().map(PathBuf::from))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// The names the user gave sessions, keyed by the session file.
fn load_session_names(path: &Path) -> HashMap<PathBuf, String> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|state| {
            state["sessionNames"].as_array().map(|names| {
                names
                    .iter()
                    .filter_map(|entry| {
                        Some((
                            PathBuf::from(entry["file"].as_str()?),
                            entry["name"].as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Step details start collapsed unless the user expanded them last time.
fn load_expand_details(path: &Path) -> bool {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|state| state["expandDetails"].as_bool())
        .unwrap_or(false)
}

fn write_atomically(path: &Path, value: &Value) -> Result<(), String> {
    let directory = path.parent().ok_or("no parent folder")?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    let contents = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

pub(crate) use crate::platform::open_in_editor;
