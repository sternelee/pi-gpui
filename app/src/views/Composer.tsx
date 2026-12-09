// The message field: the text, what sits under it (the model, the context ring,
// compact), and the actions at its end. Matches `render_composer` in
// `src/chat.rs` and the field's own metrics in `src/text_input.rs`.

import { Image, Scroll, Text, View } from "nsh";
import type { PasteEvent } from "nsh";
import { attachmentsIn, type Attachment } from "../lib/attachments";
import { Input } from "nsh/base";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";
import { ICONS } from "../ui/icons";
import { CONTENT_MAX_WIDTH } from "./ChatRows";
import type { SlashCommand } from "../lib/slash";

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
function ModelChip(props: {
  colors: ThemeColors;
  model: string;
  thinking?: string;
  onPress?: () => void;
  onPressThinking?: () => void;
}) {
  const colors = props.colors;
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 2 }}>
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
        onPress={props.onPress}
      >
        <Icon name="Sparkle" colors={colors} size="xsmall" color="muted" />
        <Text style={{ fontSize: 11, color: colors.textMuted, numberOfLines: 1 }}>
          {props.model}
        </Text>
        <Icon name="ChevronDown" colors={colors} size="xsmall" color="placeholder" />
      </View>
      {props.thinking ? (
        <View
          style={{
            height: 22,
            paddingHorizontal: 4,
            borderRadius: 5,
            alignItems: "center",
            justifyContent: "center",
            cursor: "pointer",
          }}
          onPress={props.onPressThinking}
        >
          <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{props.thinking}</Text>
        </View>
      ) : null}
    </View>
  );
}

/** The context ring: how much of the window the session has used. */
function UsageRing(props: { colors: ThemeColors; fraction: number; onPress?: () => void }) {
  const colors = props.colors;
  const size = 14;
  return (
    <View
      style={{ width: size, height: size, alignItems: "center", justifyContent: "center", cursor: "pointer" }}
      onPress={props.onPress}
    >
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

/** The model picker: octet's catalog, one row per model. */
function ModelPicker(props: {
  colors: ThemeColors;
  models: { id: string; name: string; provider: string }[];
  selected: string;
  onPick: (id: string) => void;
  onClose: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        position: "absolute",
        bottom: 34,
        left: 0,
        width: 320,
        maxHeight: 280,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.elevatedSurfaceBackground,
        overflow: "hidden",
      }}
    >
      <Scroll style={{ maxHeight: 280, padding: 4 }}>
        {props.models.map((model) => {
          const selected = model.id === props.selected;
          return (
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                height: 26,
                paddingHorizontal: 6,
                borderRadius: 4,
                backgroundColor: selected ? colors.ghostElementSelected : "transparent",
                cursor: "pointer",
              }}
              onPress={() => {
                props.onPick(model.id);
                props.onClose();
              }}
            >
              <Text
                style={{
                  flex: 1,
                  fontSize: LABEL_SIZE.small,
                  color: selected ? colors.text : colors.textMuted,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
              >
                {model.name}
              </Text>
              <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{model.provider}</Text>
            </View>
          );
        })}
      </Scroll>
    </View>
  );
}

/** The thinking picker: the levels this model accepts, one row each. */
function ThinkingPicker(props: {
  colors: ThemeColors;
  levels: { label: string; value: string }[];
  selected?: string;
  onPick: (value: string) => void;
  onClose: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        position: "absolute",
        bottom: 34,
        left: 0,
        width: 200,
        maxHeight: 240,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.elevatedSurfaceBackground,
        overflow: "hidden",
      }}
    >
      <Scroll style={{ maxHeight: 240, padding: 4 }}>
        {props.levels.map((level) => {
          const selected = level.value === props.selected;
          return (
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                height: 26,
                paddingHorizontal: 6,
                borderRadius: 4,
                backgroundColor: selected ? colors.ghostElementSelected : "transparent",
                cursor: "pointer",
              }}
              onPress={() => {
                props.onPick(level.value);
                props.onClose();
              }}
            >
              <Text
                style={{
                  flex: 1,
                  fontSize: LABEL_SIZE.small,
                  color: selected ? colors.text : colors.textMuted,
                  numberOfLines: 1,
                }}
              >
                {level.label}
              </Text>
              {selected ? <Icon name="Check" colors={colors} size="xsmall" color="accent" /> : null}
            </View>
          );
        })}
      </Scroll>
    </View>
  );
}

/** The slash menu: the commands a `/name` still matches, the highlighted one lit. */
function SlashMenu(props: {
  colors: ThemeColors;
  commands: SlashCommand[];
  highlight: number;
  onPick: (command: SlashCommand) => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        position: "absolute",
        bottom: 34,
        left: 0,
        width: 380,
        maxHeight: 260,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.elevatedSurfaceBackground,
        overflow: "hidden",
      }}
    >
      <Scroll style={{ maxHeight: 260, padding: 4 }}>
        {props.commands.map((command, index) => {
          const selected = index === props.highlight;
          return (
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 8,
                height: 30,
                paddingHorizontal: 6,
                borderRadius: 4,
                backgroundColor: selected ? colors.ghostElementSelected : "transparent",
                cursor: "pointer",
              }}
              onPress={() => props.onPick(command)}
            >
              <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>
                {`/${command.name}`}
              </Text>
              {command.arguments ? (
                <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
                  {command.arguments}
                </Text>
              ) : null}
              <Text
                style={{
                  flex: 1,
                  fontSize: 11,
                  color: colors.textMuted,
                  numberOfLines: 1,
                  textOverflow: "ellipsis",
                }}
              >
                {command.description}
              </Text>
              {command.keys ? (
                <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
                  {command.keys}
                </Text>
              ) : null}
            </View>
          );
        })}
      </Scroll>
    </View>
  );
}

/** What the ring stands for: the tokens in, out, and left. */
function UsagePanel(props: {
  colors: ThemeColors;
  usage: { contextTokens?: number; contextWindow?: number; input?: number; output?: number; cost?: number };
  onClose: () => void;
}) {
  const colors = props.colors;
  const row = (label: string, value: string) => (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8, paddingVertical: 3 }}>
      <Text style={{ flex: 1, fontSize: 11, color: colors.textMuted }}>{label}</Text>
      <Text style={{ fontSize: 11, color: colors.text }}>{value}</Text>
    </View>
  );
  const thousands = (value?: number) =>
    value === undefined ? "—" : value.toLocaleString("en-US");
  return (
    <View
      style={{
        position: "absolute",
        bottom: 34,
        left: 0,
        width: 240,
        padding: 10,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.elevatedSurfaceBackground,
      }}
    >
      {row("Context", `${thousands(props.usage.contextTokens)} / ${thousands(props.usage.contextWindow)}`)}
      {row("Input", thousands(props.usage.input))}
      {row("Output", thousands(props.usage.output))}
      {props.usage.cost !== undefined ? row("Cost", `$${props.usage.cost.toFixed(4)}`) : null}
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
  /** The catalog id of the model above, for the picker's mark. */
  modelId: string;
  thinking?: string;
  /** The levels the model accepts; empty when it has no thinking control. */
  thinkingLevels: { label: string; value: string }[];
  thinkingValue?: string;
  thinkingOpen: boolean;
  onToggleThinking: () => void;
  onPickThinking: (value: string) => void;
  usage: number;
  usageDetail: { contextTokens?: number; contextWindow?: number; input?: number; output?: number; cost?: number };
  usageOpen: boolean;
  onToggleUsage: () => void;
  models: { id: string; name: string; provider: string }[];
  /** The plugin commands that asked to sit in the message field. */
  pluginCommands: { id: string; title: string; icon: string; active: boolean }[];
  onRunPluginCommand: (id: string) => void;
  pickerOpen: boolean;
  onTogglePicker: () => void;
  onPickModel: (id: string) => void;
  /** The commands a `/name` matches, and which of them Enter would run. */
  slashCommands: SlashCommand[];
  slashHighlight: number;
  onPickSlash: (command: SlashCommand) => void;
  canCompact: boolean;
  compacting: boolean;
  onChangeText: (text: string) => void;
  onSubmit: () => void;
  onStop: () => void;
  onAskAgain: () => void;
  onCompact: () => void;
  /** The field itself, so an overlay that takes the keys can blur it. */
  onFieldRef?: (node: any) => void;
  /** A paste with files on it: the images and files it names are put in the
   * message as paths, and the text the paste carried goes in as usual. */
  onPaste?: (event: PasteEvent) => void;
  /** What the message carries besides its words. */
  attachments: Attachment[];
  /** Takes one back out of the message. */
  onRemoveAttachment: (path: string) => void;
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
          {/* The field itself: it grows with the text up to ten lines. Enter
              sends it; Shift+Enter adds a line. */}
          {/* What the message carries besides its words: each attachment by
              name, and a cross that takes it back out of the message. */}
          {props.attachments.length > 0 ? (
            <View
              style={{
                flexDirection: "row",
                flexWrap: "wrap",
                alignItems: "center",
                gap: 6,
                paddingHorizontal: 8,
                paddingTop: 8,
              }}
            >
              {props.attachments.map((attachment) => (
                <View
                  style={{
                    height: 24,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: 4,
                    paddingLeft: 6,
                    paddingRight: 2,
                    borderRadius: 5,
                    borderWidth: 1,
                    borderColor: colors.border,
                    backgroundColor: colors.elementBackground,
                  }}
                >
                  <Icon
                    name={attachment.image ? "Eye" : "File"}
                    colors={colors}
                    size="xsmall"
                    color="muted"
                  />
                  <Text style={{ fontSize: 11, color: colors.textMuted }}>{attachment.label}</Text>
                  <View
                    testID={`drop-attachment-${attachment.label}`}
                    style={{ padding: 3, borderRadius: 4, cursor: "pointer" }}
                    onPress={() => props.onRemoveAttachment(attachment.path)}
                  >
                    <Icon name="Close" colors={colors} size="xsmall" color="muted" />
                  </View>
                </View>
              ))}
            </View>
          ) : null}

          <Input
            ref={props.onFieldRef}
            testID="composer-input"
            value={props.text}
            onPaste={(event: PasteEvent) => props.onPaste?.(event)}
            onChange={(event: { value: string }) => props.onChangeText(event.value)}
            onSubmit={() => props.onSubmit()}
            placeholder={props.placeholder}
            multiline
            submitBehavior="submit"
            autoFocus={props.focused}
            style={{
              minHeight: LINE_HEIGHT + 12,
              maxHeight: LINE_HEIGHT * lines + 18,
              paddingHorizontal: 10,
              paddingVertical: 6,
              fontSize: 14,
              lineHeight: LINE_HEIGHT,
              color: colors.text,
              placeholderColor: colors.textPlaceholder,
              caretColor: colors.textAccent,
              fontFamily: props.font,
            }}
          />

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
              <ModelChip
                colors={colors}
                model={props.model}
                thinking={props.thinking}
                onPress={props.onTogglePicker}
                onPressThinking={props.onToggleThinking}
              />
              <UsageRing
                colors={colors}
                fraction={props.usage}
                onPress={props.onToggleUsage}
              />
              <IconButton
                icon={<Icon name="Compact" colors={colors} size="small" />}
                colors={colors}
                disabled={!props.canCompact}
                onPress={props.onCompact}
              />
            </View>

            <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
              {props.pluginCommands.map((command) => (
                <View
                  style={{
                    height: 22,
                    paddingHorizontal: 6,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: 4,
                    borderRadius: 5,
                    cursor: "pointer",
                    backgroundColor: command.active ? colors.errorBackground : "transparent",
                    borderWidth: command.active ? 1 : 0,
                    borderColor: colors.error,
                  }}
                  onPress={() => props.onRunPluginCommand(command.id)}
                >
                  <Image
                    src={ICONS.Tool}
                    style={{ width: 12, height: 12, tintColor: colors.iconMuted }}
                  />
                  <Text style={{ fontSize: 11, color: colors.textMuted }}>{command.title}</Text>
                </View>
              ))}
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

          {/* The menus sit over the field, so they are drawn last. */}
          {props.usageOpen ? (
            <UsagePanel
              colors={colors}
              usage={props.usageDetail}
              onClose={props.onToggleUsage}
            />
          ) : null}
          {props.pickerOpen ? (
            <ModelPicker
              colors={colors}
              models={props.models}
              selected={props.modelId}
              onPick={props.onPickModel}
              onClose={props.onTogglePicker}
            />
          ) : null}
          {props.thinkingOpen && props.thinkingLevels.length > 0 ? (
            <ThinkingPicker
              colors={colors}
              levels={props.thinkingLevels}
              selected={props.thinkingValue}
              onPick={props.onPickThinking}
              onClose={props.onToggleThinking}
            />
          ) : null}
          {props.slashCommands.length > 0 ? (
            <SlashMenu
              colors={colors}
              commands={props.slashCommands}
              highlight={props.slashHighlight}
              onPick={props.onPickSlash}
            />
          ) : null}
        </View>
      </View>
    </View>
  );
}
