// A session: its transcript, and the field that talks to it. Matches the
// `Render for ChatView` body in `src/chat.rs`.

import { Scroll, Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";
import { ChatRowView, type ChatRow } from "./ChatRows";
import { Composer } from "./Composer";

/** What a session shows before its first message. */
function EmptyState(props: { colors: ThemeColors; loading: boolean; backend: string }) {
  const colors = props.colors;
  if (props.loading) {
    return (
      <View style={{ alignItems: "center", gap: 10 }}>
        <Spinner colors={colors} size="large" color="muted" />
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
          Loading session history…
        </Text>
      </View>
    );
  }
  return (
    <View style={{ alignItems: "center", gap: 8 }}>
      <Icon name="Sparkle" colors={colors} size="large" color="placeholder" />
      <Text style={{ fontSize: LABEL_SIZE.medium, color: colors.textMuted }}>Ready</Text>
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
        Describe a task below. Enter sends it to {props.backend}.
      </Text>
    </View>
  );
}

export function ChatView(props: {
  colors: ThemeColors;
  font: string;
  rows: ChatRow[];
  loadingHistory: boolean;
  backend: string;
  wide: boolean;
  /** The open session's id, so the scroll resets when it changes. */
  sessionId?: string;
  onToggleRow: (index: number) => void;
  onAnswerApproval: (id: string, approved: boolean) => void;
  onOpenLink: (link: import("./ChatRows").SessionLink) => void;
  composer: {
    text: string;
    placeholder: string;
    focused: boolean;
    ready: boolean;
    running: boolean;
    pending: boolean;
    activity?: string;
    allowed?: string;
    model: string;
    /** The catalog id behind the name, for the picker's mark. */
    modelId: string;
    thinking?: string;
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
    pluginCommands: { id: string; title: string; icon: string; active: boolean }[];
    onRunPluginCommand: (id: string) => void;
    pickerOpen: boolean;
    onTogglePicker: () => void;
    onPickModel: (id: string) => void;
    slashCommands: import("../lib/slash").SlashCommand[];
    slashHighlight: number;
    onPickSlash: (command: import("../lib/slash").SlashCommand) => void;
    canCompact: boolean;
    compacting: boolean;
    onChangeText: (text: string) => void;
    onSubmit: () => void;
    onStop: () => void;
    onAskAgain: () => void;
    onCompact: () => void;
    /** The field itself, so the tree can take the keys from it. */
    onFieldRef?: (node: any) => void;
    /** A paste with files on it. */
    onPaste?: (event: import("nsh").PasteEvent) => void;
    /** What the message carries besides its words. */
    attachments: import("../lib/attachments").Attachment[];
    onRemoveAttachment: (path: string) => void;
  };
}) {
  const colors = props.colors;
  return (
    <View style={{ flex: 1, minHeight: 0, width: "100%", backgroundColor: colors.editorBackground }}>
      <View style={{ flex: 1, minHeight: 0, width: "100%" }}>
        {props.rows.length === 0 ? (
          <View style={{ flex: 1, alignItems: "center", justifyContent: "center" }}>
            <EmptyState
              colors={colors}
              loading={props.loadingHistory}
              backend={props.backend}
            />
          </View>
        ) : (
          <Scroll style={{ flex: 1, minHeight: 0 }}>
            {props.rows.map((row, index) => (
              <ChatRowView
                row={row}
                colors={colors}
                font={props.font}
                wide={props.wide}
                onToggleTool={() => props.onToggleRow(index)}
                onAnswerApproval={props.onAnswerApproval}
                onOpenLink={props.onOpenLink}
              />
            ))}
          </Scroll>
        )}
      </View>
      {/* Every prop here, not `{...props.composer}`: a spread of an object
          keeps the values it had when it was first drawn, while attributes
          read again when what they name changes. */}
      <Composer
        colors={colors}
        font={props.font}
        wide={props.wide}
        text={props.composer.text}
        placeholder={props.composer.placeholder}
        focused={props.composer.focused}
        ready={props.composer.ready}
        running={props.composer.running}
        pending={props.composer.pending}
        activity={props.composer.activity}
        allowed={props.composer.allowed}
        model={props.composer.model}
        modelId={props.composer.modelId}
        thinking={props.composer.thinking}
        thinkingLevels={props.composer.thinkingLevels}
        thinkingValue={props.composer.thinkingValue}
        thinkingOpen={props.composer.thinkingOpen}
        onToggleThinking={props.composer.onToggleThinking}
        onPickThinking={props.composer.onPickThinking}
        usage={props.composer.usage}
        usageDetail={props.composer.usageDetail}
        usageOpen={props.composer.usageOpen}
        onToggleUsage={props.composer.onToggleUsage}
        models={props.composer.models}
        pluginCommands={props.composer.pluginCommands}
        onRunPluginCommand={props.composer.onRunPluginCommand}
        pickerOpen={props.composer.pickerOpen}
        onTogglePicker={props.composer.onTogglePicker}
        onPickModel={props.composer.onPickModel}
        slashCommands={props.composer.slashCommands}
        slashHighlight={props.composer.slashHighlight}
        onPickSlash={props.composer.onPickSlash}
        canCompact={props.composer.canCompact}
        compacting={props.composer.compacting}
        onChangeText={props.composer.onChangeText}
        onSubmit={props.composer.onSubmit}
        onStop={props.composer.onStop}
        onAskAgain={props.composer.onAskAgain}
        onCompact={props.composer.onCompact}
        onFieldRef={props.composer.onFieldRef}
        onPaste={props.composer.onPaste}
        attachments={props.composer.attachments}
        onRemoveAttachment={props.composer.onRemoveAttachment}
      />
    </View>
  );
}
