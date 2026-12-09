// The rows of a transcript: what the user said, what the agent answered, the
// tools it ran, and the notices between them. Matches `render_row` in
// `src/chat.rs`.

import { Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";
import { displayText } from "../lib/attachments";
import { Markdown, type Block } from "./Markdown";
import { Backend } from "pi-gpui-native";

/** The room a row leaves at the sides, as `ROW_GUTTER`. */
export const ROW_GUTTER = 28;
/** The width content stops growing at, as `CONTENT_MAX_WIDTH`. */
export const CONTENT_MAX_WIDTH = 820;

export type ToolStatus = "running" | "done" | "failed";
export type Tone = "info" | "warning" | "error";

export interface UserRow {
  kind: "user";
  text: string;
  /** Sent while the agent was working, so it steers the run. */
  steering: boolean;
  /** "14:32", when it was sent. */
  at?: string;
}

export interface AssistantRow {
  kind: "assistant";
  text: string;
  /** Still arriving. */
  streaming: boolean;
  error?: string;
  /** What it thought before answering. */
  thinking: string[];
}

/** A session a tool call points at. */
export interface SessionLink {
  file: string;
  label?: string;
  state:
    | { kind: "session"; workspace: string; title: string }
    | { kind: "unavailable"; short: string; long: string }
    | { kind: "checking" };
}

export interface ToolRow {
  kind: "tool";
  name: string;
  detail: string;
  status: ToolStatus;
  output: string;
  /** "1.2 s", or "3 s" while running. */
  timing?: string;
  expanded: boolean;
  /** Other sessions this call points at. */
  links?: SessionLink[];
}

export interface NoticeRow {
  kind: "notice";
  tone: Tone;
  text: string;
}

export interface SummaryRow {
  kind: "summary";
  headline: string;
  detail: string;
  expanded: boolean;
}

export interface ApprovalRow {
  kind: "approval";
  id: string;
  prompt: string;
  detail?: string;
  /** Which kind of effect: workspace, host process, host mutation. */
  effect: string;
  /** The answer, once given. */
  answered?: boolean;
}

export type ChatRow = UserRow | AssistantRow | ToolRow | NoticeRow | SummaryRow | ApprovalRow;

/** The effects whose reach is known and contained, so "always" is offered. */
const BULK_ALLOWED = ["workspacemutation", "hostprocess"];

/** What an effect is called in the "always allow" button. */
function effectNoun(effect: string): string {
  switch (effect) {
    case "workspacemutation":
      return "edits";
    case "hostprocess":
      return "commands";
    default:
      return "this";
  }
}

/** The icon a tool draws, as `tool_icon` in `src/chat.rs`. */
function toolIcon(name: string): "Terminal" | "File" | "Tool" {
  if (name === "bash" || name === "bash (manual)") return "Terminal";
  if (["read", "write", "edit", "ls", "find", "grep"].includes(name)) return "File";
  return "Tool";
}

/** What the user said: a bordered block, with a mark when it steers. */
function UserRowView(props: { row: UserRow; colors: ThemeColors }) {
  const colors = props.colors;
  return (
    <View style={{ flexDirection: "column", gap: 4 }}>
      {props.row.steering ? (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
          <Icon name="ArrowUp" colors={colors} size="xsmall" color="accent" />
          <Text style={{ fontSize: 11, color: colors.textAccent }}>Steering message</Text>
        </View>
      ) : null}
      <View
        style={{
          paddingHorizontal: 12,
          paddingVertical: 8,
          borderRadius: 8,
          borderWidth: 1,
          borderColor: colors.border,
          backgroundColor: colors.panelBackground,
        }}
      >
        <Text style={{ fontSize: 14, lineHeight: 21, color: colors.text }}>
          {displayText(props.row.text)}
        </Text>
      </View>
    </View>
  );
}

/** The blocks of a message, parsed once per text.
 *
 * `Backend.markdown` is a Rust call, so it runs only when the text changes:
 * a streaming answer would otherwise parse on every frame.
 */
const markdownCache = new Map<string, Block[]>();

function blocksOf(text: string): Block[] {
  const cached = markdownCache.get(text);
  if (cached) return cached;
  let blocks: Block[] = [];
  try {
    blocks = JSON.parse(Backend.markdown(text));
  } catch {
    blocks = [];
  }
  // A streaming answer makes a new string every frame; keep the cache small.
  if (markdownCache.size > 64) markdownCache.clear();
  markdownCache.set(text, blocks);
  return blocks;
}

/** What the agent answered: its thoughts, then the answer. */
function AssistantRowView(props: { row: AssistantRow; colors: ThemeColors; font: string }) {
  const colors = props.colors;
  if (props.row.text.length === 0 && props.row.thinking.length === 0 && !props.row.error) {
    return null;
  }
  return (
    <View style={{ flexDirection: "column", gap: 8 }}>
      {props.row.thinking.length > 0 ? (
        <View
          style={{
            paddingLeft: 10,
            borderLeftWidth: 2,
            borderLeftColor: colors.borderVariant,
            gap: 4,
          }}
        >
          {props.row.thinking.map((thought, index) => (
            <Text
              style={{ fontSize: 12, lineHeight: 18, color: colors.textMuted, fontStyle: "italic" }}
            >
              {thought}
            </Text>
          ))}
        </View>
      ) : null}
      {props.row.text.length > 0 ? (
        <Markdown
          blocks={blocksOf(props.row.text)}
          colors={colors}
          font={props.font}
          size={14}
          lineHeight={21}
        />
      ) : null}
      {props.row.error ? (
        <View
          style={{
            paddingHorizontal: 8,
            paddingVertical: 6,
            borderRadius: 5,
            backgroundColor: colors.errorBackground,
            borderWidth: 1,
            borderColor: colors.error,
          }}
        >
          <Text style={{ fontSize: 12, color: colors.error }}>{props.row.error}</Text>
        </View>
      ) : null}
    </View>
  );
}

/** A tool call: its status, its name, what it ran on, and its output. */
function ToolRowView(props: {
  row: ToolRow;
  colors: ThemeColors;
  font: string;
  onOpenLink?: (link: SessionLink) => void;
}) {
  const colors = props.colors;
  const row = props.row;
  const status =
    row.status === "running" ? (
      <Spinner colors={colors} size="xsmall" color="accent" />
    ) : row.status === "done" ? (
      <Icon name="Check" colors={colors} size="xsmall" color="success" />
    ) : (
      <Icon name="Close" colors={colors} size="xsmall" color="error" />
    );
  return (
    <View
      style={{
        borderRadius: 6,
        borderWidth: 1,
        borderColor: colors.borderVariant,
        overflow: "hidden",
      }}
    >
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: 6,
          height: 28,
          paddingLeft: 8,
          paddingRight: 4,
          backgroundColor: colors.panelBackground,
        }}
      >
        {status}
        <Icon name={toolIcon(row.name)} colors={colors} size="xsmall" color="muted" />
        <Text style={{ fontSize: LABEL_SIZE.small, fontWeight: "500", color: colors.text }}>
          {row.name}
        </Text>
        <View style={{ flex: 1, minWidth: 0 }}>
          <Text
            style={{
              fontSize: LABEL_SIZE.small,
              color: colors.textMuted,
              fontFamily: props.font,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {row.detail}
          </Text>
        </View>
        {row.timing ? (
          <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{row.timing}</Text>
        ) : null}
        <Icon
          name={row.expanded ? "ChevronDown" : "ChevronRight"}
          colors={colors}
          size="xsmall"
          color="muted"
        />
      </View>
      {row.links && row.links.length > 0 ? (
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            gap: 6,
            paddingHorizontal: 8,
            paddingVertical: 6,
            borderTopWidth: 1,
            borderTopColor: colors.borderVariant,
          }}
        >
          {row.links.map((link) => {
            const openable = link.state.kind === "session";
            return (
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 4,
                  height: 20,
                  paddingHorizontal: 6,
                  borderRadius: 4,
                  borderWidth: 1,
                  borderColor: colors.border,
                  cursor: openable ? "pointer" : "not-allowed",
                  opacity: openable ? 1 : 0.6,
                }}
                onPress={() => props.onOpenLink?.(link)}
              >
                <Icon
                  name={openable ? "Message" : "Warning"}
                  colors={colors}
                  size="xsmall"
                  color={openable ? "accent" : "placeholder"}
                />
                <Text style={{ fontSize: 11, color: openable ? colors.textAccent : colors.textPlaceholder }}>
                  {link.label ?? (link.state.kind === "session" ? link.state.title : link.state.kind === "unavailable" ? link.state.short : "checking")}
                </Text>
              </View>
            );
          })}
        </View>
      ) : null}
      {row.expanded && row.output.length > 0 ? (
        <View
          style={{
            paddingHorizontal: 8,
            paddingVertical: 6,
            borderTopWidth: 1,
            borderTopColor: colors.borderVariant,
          }}
        >
          <Text
            style={{
              fontSize: 11,
              lineHeight: 17,
              color: colors.textMuted,
              fontFamily: props.font,
            }}
          >
            {row.output}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

/** A notice between rows: info, a warning, or a failure. */
function NoticeRowView(props: { row: NoticeRow; colors: ThemeColors }) {
  const colors = props.colors;
  const tone =
    props.row.tone === "error"
      ? { icon: "Warning" as const, color: colors.error, background: colors.errorBackground }
      : props.row.tone === "warning"
        ? { icon: "Warning" as const, color: colors.warning, background: colors.warningBackground }
        : { icon: "Info" as const, color: colors.info, background: colors.infoBackground };
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        paddingHorizontal: 8,
        paddingVertical: 6,
        borderRadius: 5,
        backgroundColor: tone.background,
      }}
    >
      <Icon name={tone.icon} colors={colors} size="xsmall" />
      <Text style={{ fontSize: 12, color: tone.color }}>{props.row.text}</Text>
    </View>
  );
}

/** A compaction or a branch summary: a headline and what it did to the count. */
function SummaryRowView(props: { row: SummaryRow; colors: ThemeColors }) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
        paddingHorizontal: 8,
        paddingVertical: 6,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.borderVariant,
        backgroundColor: colors.panelBackground,
      }}
    >
      <Icon name="Compact" colors={colors} size="xsmall" color="muted" />
      <Text style={{ fontSize: 12, color: colors.text }}>{props.row.headline}</Text>
      {props.row.detail ? (
        <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{props.row.detail}</Text>
      ) : null}
    </View>
  );
}

/** A card octet is waiting on: allow once, always, or deny. */
function ApprovalRowView(props: {
  row: ApprovalRow;
  colors: ThemeColors;
  onAnswer: (approved: boolean) => void;
}) {
  const colors = props.colors;
  // Only the kinds that reach outside the session's work get the warning
  // border, or the colour would mean nothing.
  const warn = !BULK_ALLOWED.includes(props.row.effect);
  const border = warn ? colors.warning : colors.border;
  const button = (label: string, approved: boolean, filled: boolean) => (
    <View
      style={{
        height: 22,
        paddingHorizontal: 8,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 5,
        backgroundColor: filled ? colors.elementBackground : "transparent",
        borderWidth: filled ? 0 : 1,
        borderColor: colors.border,
        cursor: "pointer",
      }}
      onPress={() => props.onAnswer(approved)}
    >
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{label}</Text>
    </View>
  );
  return (
    <View
      style={{
        gap: 8,
        padding: 10,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: border,
        backgroundColor: colors.editorBackground,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "flex-start", gap: 6 }}>
        <View style={{ paddingTop: 2 }}>
          <Icon
            name={warn ? "Warning" : "Info"}
            colors={colors}
            size="xsmall"
            color={warn ? "error" : "muted"}
          />
        </View>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text, flex: 1 }}>
          {props.row.prompt}
        </Text>
      </View>
      {props.row.detail ? (
        <Text style={{ fontSize: 11, color: colors.textMuted }}>{props.row.detail}</Text>
      ) : null}
      {props.row.answered === true ? (
        <Text style={{ fontSize: 11, color: colors.success }}>Allowed once.</Text>
      ) : props.row.answered === false ? (
        <Text style={{ fontSize: 11, color: colors.textMuted }}>Denied.</Text>
      ) : (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          {button("Allow once", true, true)}
          {BULK_ALLOWED.includes(props.row.effect)
            ? button(`Always allow ${effectNoun(props.row.effect)}`, true, false)
            : null}
          {button("Deny", false, false)}
        </View>
      )}
    </View>
  );
}

/** One row of the transcript, at the width content stops growing at. */
export function ChatRowView(props: {
  row: ChatRow;
  colors: ThemeColors;
  font: string;
  wide: boolean;
  onToggleTool: () => void;
  onAnswerApproval: (id: string, approved: boolean) => void;
  onOpenLink?: (link: SessionLink) => void;
}) {
  const colors = props.colors;
  const content = (() => {
    switch (props.row.kind) {
      case "user":
        return <UserRowView row={props.row} colors={colors} />;
      case "assistant":
        return <AssistantRowView row={props.row} colors={colors} font={props.font} />;
      case "tool":
        return (
          <ToolRowView
            row={props.row}
            colors={colors}
            font={props.font}
            onOpenLink={props.onOpenLink}
          />
        );
      case "notice":
        return <NoticeRowView row={props.row} colors={colors} />;
      case "summary":
        return <SummaryRowView row={props.row} colors={colors} />;
      case "approval": {
        const approval = props.row;
        return (
          <ApprovalRowView
            row={approval}
            colors={colors}
            onAnswer={(approved) => props.onAnswerApproval(approval.id, approved)}
          />
        );
      }
    }
  })();
  if (content === null) return null;
  return (
    <View
      style={{
        width: "100%",
        alignItems: "center",
        paddingHorizontal: ROW_GUTTER,
        paddingVertical: 6,
      }}
    >
      <View
        style={{
          width: "100%",
          maxWidth: props.wide ? undefined : CONTENT_MAX_WIDTH,
        }}
      >
        {content}
      </View>
    </View>
  );
}
