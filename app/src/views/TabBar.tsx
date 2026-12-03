// The strip of open sessions, or the name of the page that replaced them.
// Matches `render_tab_bar` and `render_tab` in `src/hub.rs`.

import { Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** The height of the tab strip, as `TAB_BAR_HEIGHT` in the gpui build. */
export const TAB_BAR_HEIGHT = 34;

export type ChatStatus = "busy" | "ready" | "stopped";

export interface Tab {
  id: string;
  /** The project the session belongs to, for the tooltip. */
  workspace: string;
  title: string;
  status: ChatStatus;
}

/** What marks a tab: a spinner while working, a dot when stopped, a message. */
function TabMarker(props: { status: ChatStatus; colors: ThemeColors }) {
  if (props.status === "busy") {
    return <Spinner colors={props.colors} size="xsmall" color="accent" />;
  }
  if (props.status === "stopped") {
    return (
      <View
        style={{
          width: 6,
          height: 6,
          borderRadius: 3,
          backgroundColor: props.colors.error,
        }}
      />
    );
  }
  return <Icon name="Message" colors={props.colors} size="xsmall" color="muted" />;
}

/** One tab: its marker, its title, and its close button. */
function TabView(props: {
  tab: Tab;
  number: number;
  active: boolean;
  colors: ThemeColors;
  onActivate: () => void;
  onClose: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexShrink: 0,
        maxWidth: 220,
        height: "100%",
        paddingLeft: 10,
        paddingRight: 4,
        gap: 6,
        borderRightWidth: 1,
        borderRightColor: colors.borderVariant,
        backgroundColor: props.active ? colors.editorBackground : "transparent",
        borderBottomWidth: props.active ? 0 : 1,
        borderBottomColor: colors.borderVariant,
        cursor: "pointer",
      }}
      onPress={props.onActivate}
    >
      <TabMarker status={props.tab.status} colors={colors} />
      <Text
        style={{
          fontSize: LABEL_SIZE.small,
          color: props.active ? colors.text : colors.textMuted,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flexShrink: 1,
        }}
      >
        {props.tab.title}
      </Text>
      <IconButton
        icon={<Icon name="Close" colors={colors} size="xsmall" />}
        colors={colors}
        size="compact"
        onPress={props.onClose}
      />
    </View>
  );
}

/** The page tab: settings and search name themselves instead of a session. */
function PageTab(props: { title: string; colors: ThemeColors }) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexShrink: 0,
        height: "100%",
        paddingHorizontal: 12,
        borderRightWidth: 1,
        borderRightColor: props.colors.borderVariant,
        backgroundColor: props.colors.editorBackground,
      }}
    >
      <Text style={{ fontSize: LABEL_SIZE.small, fontWeight: "500", color: props.colors.text }}>
        {props.title}
      </Text>
    </View>
  );
}

export function TabBar(props: {
  colors: ThemeColors;
  tabs: Tab[];
  activeId?: string;
  pageTitle?: string;
  onActivate: (id: string) => void;
  onClose: (id: string) => void;
  onCloseAll: () => void;
}) {
  const colors = props.colors;
  if (props.pageTitle) {
    return (
      <View
        style={{
          flexDirection: "row",
          width: "100%",
          height: TAB_BAR_HEIGHT,
          backgroundColor: colors.panelBackground,
        }}
      >
        <PageTab title={props.pageTitle} colors={colors} />
      </View>
    );
  }
  if (props.tabs.length === 0) return null;
  return (
    <View
      style={{
        flexDirection: "row",
        width: "100%",
        height: TAB_BAR_HEIGHT,
        backgroundColor: colors.panelBackground,
      }}
    >
      {props.tabs.length > 1 ? (
        <View
          style={{
            flexShrink: 0,
            height: "100%",
            paddingHorizontal: 4,
            alignItems: "center",
            justifyContent: "center",
            borderRightWidth: 1,
            borderRightColor: colors.borderVariant,
            borderBottomWidth: 1,
            borderBottomColor: colors.borderVariant,
          }}
        >
          <IconButton
            icon={<Icon name="CloseAll" colors={colors} size="small" />}
            colors={colors}
            size="compact"
            onPress={props.onCloseAll}
          />
        </View>
      ) : null}
      {props.tabs.map((tab, index) => (
        <TabView
          tab={tab}
          number={index + 1}
          active={tab.id === props.activeId}
          colors={colors}
          onActivate={() => props.onActivate(tab.id)}
          onClose={() => props.onClose(tab.id)}
        />
      ))}
      {/* Fills the strip and carries its bottom border. */}
      <View
        style={{
          flex: 1,
          minWidth: 0,
          height: "100%",
          borderBottomWidth: 1,
          borderBottomColor: colors.borderVariant,
        }}
      />
    </View>
  );
}
