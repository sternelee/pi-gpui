// The message field: the text, what sits under it (the model, the context ring,
// compact), and the actions at its end. Matches `render_composer` in
// `src/chat.rs` and the field's own metrics in `src/text_input.rs`.

import { Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";
import { CONTENT_MAX_WIDTH } from "./ChatRows";

/** The line height of the field, as `LINE_HEIGHT` in `src/text_input.rs`. */
const LINE_HEIGHT = 22;
/** How many lines show before the field scrolls, as `MAX_VISIBLE_LINES`. */
const MAX_VISIBLE_LINES = 10;

/** The line under the field: what the agent is doing, or how to stop it. */
function ActivityLine(props: {
  colors: ThemeColors;
  activity?: string;
  running: boolean;
  allowed?: string;
  onAskAgain?: () => void;
}) {
  const colors = props.colors;
  return (
    <View style={{ height: 22, flexDirection: "row", alignItems: "center", gap: 6 }}>
      {props.activity ? (
        <>
          <Spinner colors={colors} size="xsmall" color="accent" />
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
            {props.activity}
          </Text>
        </>
      ) : null}
      {props.allowed ? (
        <>
          <View style={{ flex: 1 }} />
          <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }} onPress={props.onAskAgain}>
            <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
              allowing {props.allowed}
            </Text>
            <Text style={{ fontSize: 11, color: colors.textAccent }}>· ask again</Text>
          </View>
        </>
      ) : null}
      {props.running ? (
        <>
          <View style={{ flex: 1 }} />
          <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
            <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>to stop</Text>
            <View
              style={{
                paddingHorizontal: 4,
                borderRadius: 3,
                borderWidth: 1,
                borderColor: colors.borderVariant,
                backgroundColor: colors.elementBackground,
              }}
            >
              <Text style={{ fontSize: 11, color: colors.textMuted }}>Esc</Text>
            </View>
          </View>
        </>
      ) : null}
    </View>
  );
}

/** The model chip: which model answers, and its thinking level. */
function ModelChip(props: { colors: ThemeColors; model: string; thinking?: string }) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 4,
        height: 22,
        paddingHorizontal: 6,
        borderRadius: 5,
        cursor: "pointer",
      }}
    >
      <Icon name="Sparkle" colors={colors} size="xsmall" color="muted" />
      <Text style={{ fontSize: 11, color: colors.textMuted, numberOfLines: 1 }}>
        {props.model}
      </Text>
      {props.thinking ? (
        <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>· {props.thinking}</Text>
      ) : null}
      <Icon name="ChevronDown" colors={colors} size="xsmall" color="placeholder" />
    </View>
  );
}

/** The context ring: how much of the window the session has used. */
function UsageRing(props: { colors: ThemeColors; fraction: number }) {
  const colors = props.colors;
  const size = 14;
  return (
    <View style={{ width: size, height: size, alignItems: "center", justifyContent: "center" }}>
      <View
        style={{
          width: size,
          height: size,
          borderRadius: size / 2,
          borderWidth: 2,
          borderColor: colors.borderVariant,
        }}
      />
      <View
        style={{
          position: "absolute",
          width: size,
          height: size,
          borderRadius: size / 2,
          borderWidth: 2,
          borderColor: props.fraction > 0.85 ? colors.error : colors.textAccent,
          borderTopColor: "transparent",
          borderRightColor: props.fraction > 0.5 ? undefined : "transparent",
          borderBottomColor: props.fraction > 0.25 ? undefined : "transparent",
          borderLeftColor: "transparent",
        }}
      />
    </View>
  );
}

export function Composer(props: {
  colors: ThemeColors;
  font: string;
  text: string;
  placeholder: string;
  focused: boolean;
  ready: boolean;
  running: boolean;
  pending: boolean;
  wide: boolean;
  activity?: string;
  allowed?: string;
  model: string;
  thinking?: string;
  usage: number;
  canCompact: boolean;
  compacting: boolean;
  onChangeText: (text: string) => void;
  onSubmit: () => void;
  onStop: () => void;
  onAskAgain: () => void;
  onCompact: () => void;
}) {
  const colors = props.colors;
  const hasText = props.text.trim().length > 0;
  const lines = Math.min(MAX_VISIBLE_LINES, Math.max(1, props.text.split("\n").length));
  return (
    <View
      style={{
        flexShrink: 0,
        width: "100%",
        alignItems: "center",
        paddingHorizontal: 20,
        paddingTop: 2,
        paddingBottom: 14,
      }}
    >
      <View
        style={{
          width: "100%",
          maxWidth: props.wide ? undefined : CONTENT_MAX_WIDTH,
          gap: 6,
        }}
      >
        <ActivityLine
          colors={colors}
          activity={props.activity}
          running={props.running}
          allowed={props.allowed}
          onAskAgain={props.onAskAgain}
        />

        <View
          style={{
            width: "100%",
            borderRadius: 8,
            borderWidth: 1,
            borderColor: props.focused ? colors.borderFocused : colors.border,
            backgroundColor: colors.panelBackground,
            opacity: props.ready ? 1 : 0.6,
          }}
        >
          {/* The field itself: it grows with the text up to ten lines. */}
          <View
            style={{
              minHeight: LINE_HEIGHT + 12,
              maxHeight: LINE_HEIGHT * lines + 18,
              paddingHorizontal: 10,
              paddingVertical: 6,
            }}
          >
            {hasText ? (
              <Text
                style={{
                  fontSize: 14,
                  lineHeight: LINE_HEIGHT,
                  color: colors.text,
                  fontFamily: props.font,
                }}
              >
                {props.text}
              </Text>
            ) : (
              <Text
                style={{
                  fontSize: 14,
                  lineHeight: LINE_HEIGHT,
                  color: colors.textPlaceholder,
                }}
              >
                {props.placeholder}
              </Text>
            )}
          </View>

          {/* Under the field: the model, the ring, compact, then the actions. */}
          <View
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: 8,
              paddingHorizontal: 8,
              paddingBottom: 6,
            }}
          >
            <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: 2 }}>
              <ModelChip colors={colors} model={props.model} thinking={props.thinking} />
              <UsageRing colors={colors} fraction={props.usage} />
              <IconButton
                icon={<Icon name="Compact" colors={colors} size="small" />}
                colors={colors}
                disabled={!props.canCompact}
                onPress={props.onCompact}
              />
            </View>

            <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
              {props.running ? (
                <IconButton
                  icon={<Icon name="Stop" colors={colors} size="xsmall" />}
                  colors={colors}
                  size="medium"
                  onPress={props.onStop}
                />
              ) : null}
              <IconButton
                icon={<Icon name="ArrowUp" colors={colors} size="xsmall" />}
                colors={colors}
                size="medium"
                disabled={!hasText || !props.ready}
                onPress={props.onSubmit}
              />
            </View>
          </View>
        </View>
      </View>
    </View>
  );
}
