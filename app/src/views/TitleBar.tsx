// The title bar: the dock toggles, the breadcrumb of the open session, what the
// agent is doing, and the window's own controls. Matches `render_title_bar` in
// `src/hub.rs`.

import { Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { colorOf, LABEL_SIZE, TITLE_BAR_HEIGHT, type ThemeColors } from "../lib/theme";

/** Room for the macOS traffic lights, as in Zed's `TRAFFIC_LIGHT_PADDING`. */
const TRAFFIC_LIGHT_PADDING = 84;

export type ChatStatus = "busy" | "ready" | "stopped";

/** The update the title bar speaks of, as the updater's status names it. */
export interface UpdateChip {
  state: "downloading" | "ready";
  version: string;
}

export interface Crumb {
  workspace: string;
  title: string;
}

/** The breadcrumb: the workspace, a chevron, then the session's title. */
function Breadcrumb(props: { crumb: Crumb; colors: ThemeColors }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6, minWidth: 0 }}>
      <Icon name="Folder" colors={props.colors} size="xsmall" color="muted" />
      <Text
        style={{
          fontSize: LABEL_SIZE.small,
          color: props.colors.textMuted,
          numberOfLines: 1,
        }}
      >
        {props.crumb.workspace}
      </Text>
      <Icon name="ChevronRight" colors={props.colors} size="xsmall" color="placeholder" />
      <Text
        style={{
          fontSize: LABEL_SIZE.small,
          fontWeight: "500",
          color: props.colors.text,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flexShrink: 1,
        }}
      >
        {props.crumb.title}
      </Text>
    </View>
  );
}

/** The update, once there is one to speak of: quiet while it downloads, a
 * button once it is staged, as the desktop app does it. */
function UpdateChipView(props: {
  update: UpdateChip;
  colors: ThemeColors;
  onRestart: () => void;
}) {
  const colors = props.colors;
  if (props.update.state === "downloading") {
    return (
      <View
        testID="downloading-update"
        style={{ flexDirection: "row", alignItems: "center", gap: 6 }}
      >
        <Spinner colors={colors} size="xsmall" color="muted" />
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
          {`Downloading ${props.update.version}`}
        </Text>
      </View>
    );
  }
  return (
    <View
      testID="restart-to-update"
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 5,
        height: 22,
        paddingHorizontal: 8,
        borderRadius: 5,
        backgroundColor: colors.elementSelected,
        cursor: "pointer",
      }}
      onPress={() => props.onRestart()}
    >
      <Icon name="Refresh" colors={colors} size="xsmall" color="accent" />
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textAccent }}>
        Restart to update
      </Text>
    </View>
  );
}

/** What the agent is doing, at the right of the bar. */
function Status(props: { status: ChatStatus; colors: ThemeColors }) {
  if (props.status === "busy") {
    return (
      <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
        <Spinner colors={props.colors} size="xsmall" color="accent" />
        <Text style={{ fontSize: LABEL_SIZE.small, color: props.colors.textMuted }}>Working</Text>
      </View>
    );
  }
  const ready = props.status === "ready";
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
      <View
        style={{
          width: 6,
          height: 6,
          borderRadius: 3,
          backgroundColor: ready ? props.colors.success : props.colors.error,
        }}
      />
      <Text style={{ fontSize: LABEL_SIZE.small, color: props.colors.textMuted }}>
        {ready ? "Ready" : "Stopped"}
      </Text>
    </View>
  );
}

/** A title bar button for a dock, shown only while the dock holds panels. */
function DockToggle(props: {
  side: "left" | "right";
  colors: ThemeColors;
  shown: boolean;
  onPress: () => void;
}) {
  if (!props.shown) return <View style={{ width: 0 }} />;
  return (
    <IconButton
      icon={<Icon name={props.side === "left" ? "PanelLeft" : "PanelRight"} colors={props.colors} size="xsmall" />}
      colors={props.colors}
      onPress={props.onPress}
    />
  );
}

export function TitleBar(props: {
  colors: ThemeColors;
  active: boolean;
  crumb?: Crumb;
  pageTitle?: string;
  status?: ChatStatus;
  leftDockShown: boolean;
  rightDockShown: boolean;
  detailsExpanded: boolean;
  hasSessions: boolean;
  update?: UpdateChip;
  onRestartToUpdate: () => void;
  onToggleLeftDock: () => void;
  onToggleRightDock: () => void;
  onToggleDetails: () => void;
  onOpenSettings: () => void;
  onReloadSessions: () => void;
}) {
  const colors = props.colors;
  const textColor = props.active ? colors.text : colors.textMuted;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        alignSelf: "stretch",
        minHeight: TITLE_BAR_HEIGHT,
        backgroundColor: props.active ? colors.titleBarBackground : colors.titleBarInactiveBackground,
        borderBottomWidth: 1,
        borderBottomColor: colors.borderVariant,
        paddingRight: 10,
        gap: 12,
      }}
    >
      <View style={{ width: TRAFFIC_LIGHT_PADDING, height: TITLE_BAR_HEIGHT }} />
      <DockToggle
        side="left"
        colors={colors}
        shown={props.leftDockShown}
        onPress={props.onToggleLeftDock}
      />

      {/* The breadcrumb takes the room it needs, and no more. */}
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row" }}>
        {props.pageTitle ? (
          <Text style={{ fontSize: LABEL_SIZE.small, fontWeight: "500", color: textColor }}>
            {props.pageTitle}
          </Text>
        ) : props.crumb ? (
          <Breadcrumb crumb={props.crumb} colors={colors} />
        ) : (
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>Pi GPUI</Text>
        )}
      </View>

      {props.status ? <Status status={props.status} colors={colors} /> : null}

      {props.update ? (
        <UpdateChipView
          update={props.update}
          colors={colors}
          onRestart={props.onRestartToUpdate}
        />
      ) : null}

      {props.hasSessions ? (
        <IconButton
          icon={<Icon name="Refresh" colors={colors} size="xsmall" />}
          colors={colors}
          onPress={props.onReloadSessions}
        />
      ) : null}

      <IconButton
        icon={
          <Icon
            name={props.detailsExpanded ? "Eye" : "EyeOff"}
            colors={colors}
            size="xsmall"
          />
        }
        colors={colors}
        onPress={props.onToggleDetails}
      />

      <DockToggle
        side="right"
        colors={colors}
        shown={props.rightDockShown}
        onPress={props.onToggleRightDock}
      />

      <IconButton
        icon={<Icon name="Gear" colors={colors} size="xsmall" />}
        colors={colors}
        onPress={props.onOpenSettings}
      />
    </View>
  );
}
