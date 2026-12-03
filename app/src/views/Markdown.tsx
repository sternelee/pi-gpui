// A message's Markdown, drawn as the gpui build draws it: the same parser
// (`pi-core`), the same proportions from Zed's agent style.

import { Image, Text, View } from "nsh";
import { ICONS } from "../ui/icons";
import { LABEL_SIZE, SYNTAX_DARK, type SyntaxColors, type ThemeColors } from "../lib/theme";
import { Backend } from "pi-gpui-native";

/** How one run of text is drawn. */
export interface Span {
  start: number;
  end: number;
  bold: boolean;
  italic: boolean;
  code: boolean;
  strike: boolean;
  link?: string;
}

/** A block's text and its styled runs. */
export interface Inline {
  text: string;
  spans: Span[];
}

export type Block =
  | { kind: "paragraph"; tight: boolean; inline: Inline }
  | { kind: "heading"; level: number; inline: Inline }
  | { kind: "code"; language?: string; text: string }
  | { kind: "rule" }
  | { kind: "quote"; children: Block[] }
  | { kind: "list"; start?: number; items: { task?: boolean; children: Block[] }[] }
  | { kind: "table"; header: boolean; rows: Inline[][] };

/** Spacing between blocks, from Zed's agent markdown style. */
const PARAGRAPH_SPACING = 8;
/** Zed's agent heading sizes, as a multiple of the body. */
const HEADING_SCALE = [1.15, 1.1, 1.05, 1, 0.95, 0.875];

/** The inline runs of a block, as nested `<Text>` spans. */
function InlineText(props: {
  inline: Inline;
  colors: ThemeColors;
  size: number;
  lineHeight: number;
  font: string;
  weight?: "400" | "500" | "600";
}) {
  const colors = props.colors;
  const inline = props.inline;
  // A run's style, as the span draws it.
  const spanStyle = (span: Span) => ({
    fontWeight: span.bold ? ("600" as const) : (props.weight ?? ("400" as const)),
    fontStyle: span.italic ? ("italic" as const) : ("normal" as const),
    textDecorationLine: span.strike ? ("line-through" as const) : ("none" as const),
    ...(span.code
      ? {
          fontFamily: props.font,
          fontSize: props.size - 1,
          backgroundColor: colors.codeBlockBackground,
        }
      : {}),
    ...(span.link ? { color: colors.textAccent } : {}),
  });
  // The text is one paragraph; its runs are spans of it.
  if (inline.spans.length === 0) {
    return (
      <Text
        style={{
          fontSize: props.size,
          lineHeight: props.lineHeight,
          color: colors.text,
          fontWeight: props.weight ?? "400",
        }}
      >
        {inline.text}
      </Text>
    );
  }
  const children: any[] = [];
  let cursor = 0;
  for (const span of inline.spans) {
    if (span.start > cursor) {
      children.push(
        <Text style={{ fontSize: props.size, lineHeight: props.lineHeight, color: colors.text }}>
          {inline.text.slice(cursor, span.start)}
        </Text>,
      );
    }
    children.push(
      <Text style={{ fontSize: props.size, lineHeight: props.lineHeight, ...spanStyle(span) }}>
        {inline.text.slice(span.start, span.end)}
      </Text>,
    );
    cursor = span.end;
  }
  if (cursor < inline.text.length) {
    children.push(
      <Text style={{ fontSize: props.size, lineHeight: props.lineHeight, color: colors.text }}>
        {inline.text.slice(cursor)}
      </Text>,
    );
  }
  return (
    <Text style={{ fontSize: props.size, lineHeight: props.lineHeight, color: colors.text }}>
      {children}
    </Text>
  );
}

/** One colored run of a code block. */
interface HighlightSpan {
  start: number;
  end: number;
  color: string;
}

/** The colored ranges of a block, cached: a block re-drawn every frame is
 * highlighted once, and once per change while it streams. */
const highlightCache = new Map<string, HighlightSpan[]>();

function highlightOf(code: string, language: string, syntax: SyntaxColors): HighlightSpan[] {
  const key = `${language}\u0000${code}`;
  const cached = highlightCache.get(key);
  if (cached) return cached;
  let spans: HighlightSpan[] = [];
  try {
    spans = JSON.parse(Backend.highlight(code, language, JSON.stringify(syntax)));
  } catch {
    spans = [];
  }
  if (highlightCache.size > 128) highlightCache.clear();
  highlightCache.set(key, spans);
  return spans;
}

/** A code block's text, one `<Text>` span per colored run. */
function CodeText(props: {
  text: string;
  language?: string;
  colors: ThemeColors;
  syntax: SyntaxColors;
  font: string;
  size: number;
}) {
  const colors = props.colors;
  const lineHeight = props.size * 1.5;
  const base = { fontSize: props.size, lineHeight, fontFamily: props.font, color: colors.text };
  // An unknown language, or a block too large, stays plain.
  const spans = props.language ? highlightOf(props.text, props.language, props.syntax) : [];
  if (spans.length === 0) {
    return <Text style={base}>{props.text}</Text>;
  }
  const children: any[] = [];
  let cursor = 0;
  for (const span of spans) {
    if (span.start > cursor) {
      children.push(<Text style={base}>{props.text.slice(cursor, span.start)}</Text>);
    }
    children.push(
      <Text style={{ ...base, color: span.color }}>
        {props.text.slice(span.start, span.end)}
      </Text>,
    );
    cursor = span.end;
  }
  if (cursor < props.text.length) {
    children.push(<Text style={base}>{props.text.slice(cursor)}</Text>);
  }
  return <Text style={base}>{children}</Text>;
}

/** A fenced code block: its own surface, in the code font. */
function CodeBlock(props: {
  text: string;
  language?: string;
  colors: ThemeColors;
  syntax: SyntaxColors;
  font: string;
  size: number;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.borderVariant,
        backgroundColor: colors.codeBlockBackground,
        overflow: "hidden",
      }}
    >
      {props.language ? (
        <View style={{ paddingHorizontal: 10, paddingTop: 6 }}>
          <Text style={{ fontSize: 10, color: colors.textPlaceholder }}>{props.language}</Text>
        </View>
      ) : null}
      <View style={{ paddingHorizontal: 10, paddingVertical: 8 }}>
        <CodeText
          text={props.text}
          language={props.language}
          colors={colors}
          syntax={props.syntax}
          font={props.font}
          size={props.size}
        />
      </View>
    </View>
  );
}

/** One block, at the body size its parent gives it. */
function BlockView(props: {
  block: Block;
  colors: ThemeColors;
  syntax: SyntaxColors;
  font: string;
  body: number;
  line: number;
  first: boolean;
  last: boolean;
}) {
  const colors = props.colors;
  const block = props.block;
  const top = (margin: number) => (props.first ? 0 : margin);
  const bottom = (margin: number) => (props.last ? 0 : margin);
  switch (block.kind) {
    case "paragraph":
      return (
        <View style={{ paddingTop: top(block.tight ? 2 : PARAGRAPH_SPACING), paddingBottom: bottom(block.tight ? 2 : PARAGRAPH_SPACING) }}>
          <InlineText
            inline={block.inline}
            colors={colors}
            size={props.body}
            lineHeight={props.line}
            font={props.font}
          />
        </View>
      );
    case "heading": {
      const size = Math.round(props.body * HEADING_SCALE[Math.min(block.level - 1, 5)]);
      return (
        <View
          style={{
            paddingTop: top(block.level === 1 ? 16 : 24),
            paddingBottom: bottom(4),
          }}
        >
          <InlineText
            inline={block.inline}
            colors={colors}
            size={size}
            lineHeight={Math.max(props.line, Math.round(size * 1.3))}
            font={props.font}
            weight="600"
          />
        </View>
      );
    }
    case "code":
      return (
        <View style={{ paddingTop: top(PARAGRAPH_SPACING), paddingBottom: bottom(PARAGRAPH_SPACING) }}>
          <CodeBlock
            text={block.text}
            language={block.language}
            colors={colors}
            syntax={props.syntax}
            font={props.font}
            size={Math.max(10, props.body - 2)}
          />
        </View>
      );
    case "rule":
      return (
        <View
          style={{
            paddingTop: top(PARAGRAPH_SPACING),
            paddingBottom: bottom(PARAGRAPH_SPACING),
          }}
        >
          <View style={{ height: 1, backgroundColor: colors.borderVariant }} />
        </View>
      );
    case "quote":
      return (
        <View
          style={{
            paddingTop: top(PARAGRAPH_SPACING),
            paddingBottom: bottom(PARAGRAPH_SPACING),
            paddingLeft: 16,
            borderLeftWidth: 2,
            borderLeftColor: colors.borderVariant,
          }}
        >
          {block.children.map((child, index) => (
            <BlockView
              block={child}
              colors={colors}
              syntax={props.syntax}
              font={props.font}
              body={props.body}
              line={props.line}
              first={index === 0}
              last={index === block.children.length - 1}
            />
          ))}
        </View>
      );
    case "list":
      return (
        <View
          style={{
            paddingTop: top(PARAGRAPH_SPACING),
            paddingBottom: bottom(PARAGRAPH_SPACING),
            gap: 4,
          }}
        >
          {block.items.map((item, index) => (
            <View style={{ flexDirection: "row", alignItems: "flex-start", gap: 4 }}>
              <View style={{ paddingLeft: 10, minWidth: 22 }}>
                {item.task !== undefined ? (
                  <Image
                    src={item.task ? ICONS.Check : ICONS.Dash}
                    style={{ width: 10, height: 10, tintColor: item.task ? colors.success : colors.textPlaceholder }}
                  />
                ) : (
                  <Text style={{ fontSize: props.body, color: colors.textMuted }}>
                    {block.start !== undefined ? `${block.start + index}.` : "•"}
                  </Text>
                )}
              </View>
              <View style={{ flex: 1, minWidth: 0 }}>
                {item.children.map((child, childIndex) => (
                  <BlockView
                    block={child}
                    colors={colors}
                    syntax={props.syntax}
                    font={props.font}
                    body={props.body}
                    line={props.line}
                    first={childIndex === 0}
                    last={childIndex === item.children.length - 1}
                  />
                ))}
              </View>
            </View>
          ))}
        </View>
      );
    case "table": {
      const columns = Math.max(...block.rows.map((row) => row.length), 1);
      return (
        <View
          style={{
            paddingTop: top(PARAGRAPH_SPACING),
            paddingBottom: bottom(PARAGRAPH_SPACING),
            borderRadius: 5,
            borderWidth: 1,
            borderColor: colors.borderVariant,
            overflow: "hidden",
          }}
        >
          {block.rows.map((row, rowIndex) => {
            const isHeader = block.header && rowIndex === 0;
            return (
              <View
                style={{
                  flexDirection: "row",
                  backgroundColor: isHeader ? colors.panelBackground : "transparent",
                  borderBottomWidth: rowIndex === block.rows.length - 1 ? 0 : 1,
                  borderBottomColor: colors.borderVariant,
                }}
              >
                {Array.from({ length: columns }).map((_, columnIndex) => (
                  <View
                    style={{
                      flex: 1,
                      minWidth: 0,
                      paddingHorizontal: 8,
                      paddingVertical: 5,
                    }}
                  >
                    {row[columnIndex] ? (
                      <InlineText
                        inline={row[columnIndex]}
                        colors={colors}
                        size={Math.max(11, props.body - 2)}
                        lineHeight={Math.round(props.body * 1.4)}
                        font={props.font}
                        weight={isHeader ? "600" : "400"}
                      />
                    ) : null}
                  </View>
                ))}
              </View>
            );
          })}
        </View>
      );
    }
  }
}

/** A message's Markdown: its blocks, one under the other. */
export function Markdown(props: {
  blocks: Block[];
  colors: ThemeColors;
  font: string;
  size: number;
  lineHeight: number;
  /** The code colors; the dark palette unless the theme says otherwise. */
  syntax?: SyntaxColors;
}) {
  return (
    <View style={{ flexDirection: "column" }}>
      {props.blocks.map((block, index) => (
        <BlockView
          block={block}
          colors={props.colors}
          syntax={props.syntax ?? SYNTAX_DARK}
          font={props.font}
          body={props.size}
          line={props.lineHeight}
          first={index === 0}
          last={index === props.blocks.length - 1}
        />
      ))}
    </View>
  );
}
