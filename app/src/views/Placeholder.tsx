// What the main column shows when no session is open. Matches
// `render_placeholder` in `src/hub.rs`.

import { Text, View } from "nsh";
import { Icon } from "../ui/icons";
import { Button } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** A key hint chip, as `KeyHint` in `src/ui/list_item.rs`. */
function KeyHint(props: { keys: string; colors: ThemeColors }) {
  return (
    <View
      style={{
        paddingHorizontal: 4,
        borderRadius: 3,
        borderWidth: 1,
        borderColor: props.colors.borderVariant,
        backgroundColor: props.colors.elementBackground,
      }}
    >
      <Text style={{ fontSize: 11, color: props.colors.textMuted }}>{props.keys}</Text>
    </View>
  );
}

export function Placeholder(props: {
  colors: ThemeColors;
  noWorkspaces: boolean;
  onAddWorkspace: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        flex: 1,
        alignItems: "center",
        justifyContent: "center",
        gap: 10,
        backgroundColor: colors.editorBackground,
      }}
    >
      <Icon
        name={props.noWorkspaces ? "Folder" : "Message"}
        colors={colors}
        size="large"
        color="placeholder"
      />
      <Text style={{ fontSize: LABEL_SIZE.medium, color: colors.textMuted }}>
        {props.noWorkspaces
          ? "Add a project folder to get started"
          : "Pick a session on the left or start a new one"}
      </Text>
      {props.noWorkspaces ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <Button
            label="Add project"
            icon={<Icon name="Plus" colors={colors} size="xsmall" />}
            style="filled"
            size="medium"
            colors={colors}
            onPress={props.onAddWorkspace}
          />
          <KeyHint keys="⌘O" colors={colors} />
        </View>
      ) : (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
            New session
          </Text>
          <KeyHint keys="⌘N" colors={colors} />
        </View>
      )}
    </View>
  );
}
