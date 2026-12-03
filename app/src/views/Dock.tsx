// A sidebar dock: its header (the panel's name, or a tab per panel) and the
// panel itself. Matches `render_dock` and `render_dock_header` in `src/hub.rs`.

import { Text, View } from "nsh";
import { Icon } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

export type PanelKind = "sessions" | "files" | "diff";

/** The icon and title each panel shows. */
const PANEL: Record<PanelKind, { icon: "Message" | "Folder" | "Diff"; title: string }> = {
  sessions: { icon: "Message", title: "Sessions" },
  files: { icon: "Folder", title: "Files" },
  diff: { icon: "Diff", title: "Changes" },
};

/** The header of a dock: one title, or a tab per panel it holds. */
function DockHeader(props: {
  colors: ThemeColors;
  panels: PanelKind[];
  active: PanelKind;
  side: "left" | "right";
  onShowPanel: (kind: PanelKind) => void;
  onSearchSessions?: () => void;
  onAddWorkspace?: () => void;
}) {
  const colors = props.colors;
  const tabbed = props.panels.length > 1;
  const actions =
    props.active === "sessions" ? (
      <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
        <IconButton
          icon={<Icon name="Search" colors={colors} size="xsmall" />}
          colors={colors}
          onPress={props.onSearchSessions}
        />
        <IconButton
          icon={<Icon name="Plus" colors={colors} size="xsmall" />}
          colors={colors}
          onPress={props.onAddWorkspace}
        />
      </View>
    ) : null;
  return (
    <View
      style={{
        flexShrink: 0,
        height: 40,
        paddingLeft: tabbed ? 8 : 12,
        paddingRight: 8,
        gap: 4,
        flexDirection: "row",
        alignItems: "center",
      }}
    >
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center" }}>
        {tabbed ? (
          <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
            {props.panels.map((kind) => {
              const selected = kind === props.active;
              return (
                <View
                  style={{
                    flexShrink: 0,
                    height: 24,
                    paddingHorizontal: 6,
                    gap: 5,
                    borderRadius: 5,
                    flexDirection: "row",
                    alignItems: "center",
                    cursor: "pointer",
                    backgroundColor: selected ? colors.ghostElementSelected : "transparent",
                  }}
                  onPress={() => props.onShowPanel(kind)}
                >
                  <Icon
                    name={PANEL[kind].icon}
                    colors={colors}
                    size="small"
                    color={selected ? "default" : "muted"}
                  />
                  {selected ? (
                    <Text
                      style={{
                        fontSize: LABEL_SIZE.small,
                        fontWeight: "500",
                        color: colors.text,
                      }}
                    >
                      {PANEL[kind].title}
                    </Text>
                  ) : null}
                </View>
              );
            })}
          </View>
        ) : (
          <Text
            style={{ fontSize: LABEL_SIZE.small, fontWeight: "500", color: colors.textMuted }}
          >
            {PANEL[props.active].title}
          </Text>
        )}
      </View>
      {actions}
    </View>
  );
}

export function Dock(props: {
  colors: ThemeColors;
  side: "left" | "right";
  width: number;
  panels: PanelKind[];
  active: PanelKind;
  onShowPanel: (kind: PanelKind) => void;
  onSearchSessions?: () => void;
  onAddWorkspace?: () => void;
  /** Sits on its edge of the window, over the main column. */
  floating?: boolean;
  children: any;
}) {
  return (
    <View
      style={{
        width: props.width,
        flexShrink: 0,
        position: props.floating ? "absolute" : "relative",
        top: props.floating ? 0 : undefined,
        height: props.floating ? "100%" : undefined,
        left: props.floating && props.side === "left" ? 0 : undefined,
        right: props.floating && props.side === "right" ? 0 : undefined,
        backgroundColor: props.colors.panelBackground,
        borderRightWidth: props.side === "left" ? 1 : 0,
        borderLeftWidth: props.side === "right" ? 1 : 0,
        borderColor: props.colors.borderVariant,
      }}
    >
      <View style={{ flex: 1, minHeight: 0 }}>
        <DockHeader
          colors={props.colors}
          panels={props.panels}
          active={props.active}
          side={props.side}
          onShowPanel={props.onShowPanel}
          onSearchSessions={props.onSearchSessions}
          onAddWorkspace={props.onAddWorkspace}
        />
        <View style={{ flex: 1, minHeight: 0 }}>{props.children}</View>
      </View>
    </View>
  );
}
