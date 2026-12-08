// The line above the main content: what the app last had to say — a command it
// does not know, a run it stopped, a change it could not make. Matches the
// `notice` row `render` puts under the tab bar in `src/hub.rs`.

import { Text, View } from "nsh";
import { Icon } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

export function NoticeBar(props: {
  colors: ThemeColors;
  tone: "info" | "warning" | "error";
  text: string;
  onDismiss: () => void;
}) {
  const colors = props.colors;
  const tone =
    props.tone === "error"
      ? { icon: "Warning" as const, color: colors.error, background: colors.errorBackground }
      : props.tone === "warning"
        ? { icon: "Warning" as const, color: colors.warning, background: colors.warningBackground }
        : { icon: "Info" as const, color: colors.info, background: colors.infoBackground };
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        flexShrink: 0,
        gap: 8,
        paddingHorizontal: 12,
        paddingVertical: 6,
        backgroundColor: tone.background,
        borderBottomWidth: 1,
        borderColor: tone.color,
      }}
    >
      <Icon name={tone.icon} colors={colors} size="xsmall" />
      <Text style={{ flex: 1, fontSize: LABEL_SIZE.small, color: tone.color }}>
        {props.text}
      </Text>
      <IconButton
        colors={colors}
        size="compact"
        accessibilityLabel="Dismiss"
        icon={<Icon name="Close" colors={colors} size="xsmall" />}
        onPress={props.onDismiss}
      />
    </View>
  );
}
