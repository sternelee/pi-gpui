// The left dock: one block per workspace, its sessions under it. Matches
// `render_sessions_panel`, `render_workspace` and `render_session_row` in
// `src/hub.rs`.

import { Scroll, Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** The height of a sidebar row, as `ROW_HEIGHT` in `src/ui/list_item.rs`. */
const ROW_HEIGHT = 28;
/** How far one indent level moves a row, as `INDENT_WIDTH`. */
const INDENT_WIDTH = 14;

export interface SessionRow {
  id: string;
  title: string;
  /** "3m ago", when the listing knows it. */
  age?: string;
  /** Open in a tab. */
  open: boolean;
  /** The agent is working on it. */
  running: boolean;
  /** The user hid it from the list. */
  hidden: boolean;
}

export interface WorkspaceEntry {
  path: string;
  name: string;
  expanded: boolean;
  /** Reading the session listing. */
  refreshing: boolean;
  /** A session under it is working. */
  running: boolean;
  sessions: SessionRow[];
  /** The listing has not been read yet. */
  loading: boolean;
}

/** A sidebar row: the shape every entry in the dock uses. */
function Row(props: {
  colors: ThemeColors;
  indent?: number;
  selected?: boolean;
  leading?: any;
  trailing?: any;
  children: any;
  onPress?: () => void;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        width: "100%",
        height: ROW_HEIGHT,
        paddingLeft: 6 + (props.indent ?? 0) * INDENT_WIDTH,
        paddingRight: 4,
        borderRadius: 5,
        backgroundColor: props.selected ? props.colors.ghostElementSelected : "transparent",
        cursor: props.onPress ? "pointer" : "default",
      }}
      onPress={props.onPress}
    >
      {props.leading ? (
        <View style={{ flexDirection: "row", flexShrink: 0, alignItems: "center", gap: 4 }}>
          {props.leading}
        </View>
      ) : null}
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: 6,
          flex: 1,
          minWidth: 0,
          overflow: "hidden",
        }}
      >
        {props.children}
      </View>
      {props.trailing ? (
        <View style={{ flexDirection: "row", flexShrink: 0, alignItems: "center" }}>
          {props.trailing}
        </View>
      ) : null}
    </View>
  );
}

/** A workspace: its chevron, its folder, its name, and its own buttons. */
function WorkspaceHeader(props: {
  entry: WorkspaceEntry;
  colors: ThemeColors;
  onToggle: () => void;
  onNewSession: () => void;
  onRemove: () => void;
}) {
  const colors = props.colors;
  const status = props.entry.refreshing ? (
    <Spinner colors={colors} size="xsmall" />
  ) : props.entry.running ? (
    <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: colors.textAccent }} />
  ) : null;
  return (
    <Row
      colors={colors}
      onPress={props.onToggle}
      leading={
        <>
          <Icon
            name={props.entry.expanded ? "ChevronDown" : "ChevronRight"}
            colors={colors}
            size="xsmall"
            color="muted"
          />
          <Icon
            name={props.entry.expanded ? "FolderOpen" : "Folder"}
            colors={colors}
            size="small"
            color="muted"
          />
        </>
      }
      trailing={
        <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
          <IconButton
            icon={<Icon name="Plus" colors={colors} size="xsmall" />}
            colors={colors}
            size="compact"
            onPress={props.onNewSession}
          />
          <IconButton
            icon={<Icon name="Close" colors={colors} size="xsmall" />}
            colors={colors}
            size="compact"
            disabled={props.entry.running}
            onPress={props.onRemove}
          />
        </View>
      }
    >
      <Text
        style={{
          fontSize: LABEL_SIZE.small,
          fontWeight: "500",
          color: colors.text,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flexShrink: 1,
        }}
      >
        {props.entry.name}
      </Text>
      {status}
    </Row>
  );
}

/** One session: its marker, its title, and how long ago it was written. */
function SessionItem(props: {
  row: SessionRow;
  colors: ThemeColors;
  active: boolean;
  renaming: boolean;
  draft: string;
  onPress: () => void;
  onRename: () => void;
  onDraft: (text: string) => void;
  onCommit: () => void;
}) {
  const colors = props.colors;
  const marker = props.row.running ? (
    <Spinner colors={colors} size="xsmall" color="accent" />
  ) : props.row.open ? (
    <Icon name="Message" colors={colors} size="xsmall" color="accent" />
  ) : (
    <Icon name="Message" colors={colors} size="xsmall" color="placeholder" />
  );
  return (
    <Row
      colors={colors}
      indent={1}
      selected={props.active}
      onPress={props.onPress}
      leading={marker}
      trailing={
        props.row.age ? (
          <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{props.row.age}</Text>
        ) : null
      }
    >
      {props.renaming ? (
        <View
          style={{
            flex: 1,
            height: 20,
            paddingHorizontal: 4,
            borderRadius: 4,
            borderWidth: 1,
            borderColor: colors.borderFocused,
            backgroundColor: colors.editorBackground,
          }}
        >
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>
            {props.draft.length > 0 ? props.draft : props.row.title}
          </Text>
        </View>
      ) : (
        <Text
          style={{
            fontSize: LABEL_SIZE.small,
            color: props.active ? colors.text : colors.textMuted,
            numberOfLines: 1,
            textOverflow: "ellipsis",
            flexShrink: 1,
          }}
          // A click opens the session, as the row around it does; renaming is
          // the row's other action, until the session menu `render_session_menu`
          // draws has a port of its own.
          onContextMenu={props.onRename}
        >
          {props.row.title}
        </Text>
      )}
    </Row>
  );
}

/** A workspace block: its header, then its sessions. */
function WorkspaceBlock(props: {
  entry: WorkspaceEntry;
  colors: ThemeColors;
  activeId?: string;
  showHidden: boolean;
  onToggle: () => void;
  onNewSession: () => void;
  onRemove: () => void;
  onOpenSession: (id: string) => void;
  onToggleHidden: () => void;
  renaming?: string;
  renameDraft?: string;
  onStartRename?: (id: string) => void;
  onRenameDraft?: (text: string) => void;
  onCommitRename?: () => void;
}) {
  const colors = props.colors;
  const hiddenCount = props.entry.sessions.filter((row) => row.hidden).length;
  const visible = props.entry.sessions.filter((row) => !row.hidden || props.showHidden);
  return (
    <View style={{ flexDirection: "column", marginBottom: 2, borderRadius: 5 }}>
      <WorkspaceHeader
        entry={props.entry}
        colors={colors}
        onToggle={props.onToggle}
        onNewSession={props.onNewSession}
        onRemove={props.onRemove}
      />
      {props.entry.expanded ? (
        <>
          {visible.map((row) => (
            <SessionItem
              row={row}
              colors={colors}
              active={row.id === props.activeId}
              renaming={props.renaming === row.id}
              draft={props.renameDraft ?? ""}
              onPress={() => props.onOpenSession(row.id)}
              onRename={() => props.onStartRename?.(row.id)}
              onDraft={(text) => props.onRenameDraft?.(text)}
              onCommit={() => props.onCommitRename?.()}
            />
          ))}
          {hiddenCount > 0 ? (
            <Row colors={colors} indent={1} onPress={props.onToggleHidden}>
              <Icon
                name={props.showHidden ? "Eye" : "EyeOff"}
                colors={colors}
                size="xsmall"
                color="placeholder"
              />
              <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
                {props.showHidden
                  ? "Hide hidden sessions"
                  : hiddenCount === 1
                    ? "1 hidden session"
                    : `${hiddenCount} hidden sessions`}
              </Text>
            </Row>
          ) : null}
          {visible.length === 0 && hiddenCount === 0 ? (
            <View
              style={{
                height: 26,
                paddingLeft: 6 + INDENT_WIDTH,
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
              }}
            >
              {props.entry.loading ? (
                <>
                  <Spinner colors={colors} size="xsmall" />
                  <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
                    Loading sessions…
                  </Text>
                </>
              ) : (
                <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
                  No sessions yet
                </Text>
              )}
            </View>
          ) : null}
        </>
      ) : null}
    </View>
  );
}

export function SessionsPanel(props: {
  colors: ThemeColors;
  workspaces: WorkspaceEntry[];
  activeId?: string;
  showHidden: Record<string, boolean>;
  onToggleWorkspace: (path: string) => void;
  onNewSession: (path: string) => void;
  onRemoveWorkspace: (path: string) => void;
  onOpenSession: (id: string) => void;
  onToggleHidden: (path: string) => void;
  renaming?: string;
  renameDraft?: string;
  onStartRename?: (id: string) => void;
  onRenameDraft?: (text: string) => void;
  onCommitRename?: () => void;
}) {
  return (
    <View style={{ flex: 1, minHeight: 0, width: "100%" }}>
      <View style={{ flex: 1, minHeight: 0, paddingHorizontal: 6, paddingBottom: 10 }}>
        {props.workspaces.length === 0 ? (
          <Text style={{ fontSize: 12, color: props.colors.textPlaceholder }}>
            No projects yet
          </Text>
        ) : null}
        {props.workspaces.map((entry) => (
          <WorkspaceBlock
            entry={entry}
            colors={props.colors}
            activeId={props.activeId}
            showHidden={props.showHidden[entry.path] ?? false}
            onToggle={() => props.onToggleWorkspace(entry.path)}
            onNewSession={() => props.onNewSession(entry.path)}
            onRemove={() => props.onRemoveWorkspace(entry.path)}
            onOpenSession={props.onOpenSession}
            onToggleHidden={() => props.onToggleHidden(entry.path)}
            renaming={props.renaming}
            renameDraft={props.renameDraft}
            onStartRename={props.onStartRename}
            onRenameDraft={props.onRenameDraft}
            onCommitRename={props.onCommitRename}
          />
        ))}
      </View>
    </View>
  );
}
