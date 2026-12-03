// The changes panel: one block per changed file, its lines under it. Matches
// `render_file` and `render_file_lines` in `src/diff.rs`.

import { Scroll, Text, View } from "nsh";
import { Icon } from "../ui/icons";
import { LABEL_SIZE, SYNTAX_DARK, type SyntaxColors, type ThemeColors } from "../lib/theme";
import { Backend } from "pi-gpui-native";

/** How many lines of one file are drawn, as `MAX_LINES_PER_FILE`. */
const MAX_LINES_PER_FILE = 1500;

export type FileStatus = "modified" | "added" | "deleted" | "renamed" | "untracked";
export type LineKind = "hunk" | "context" | "added" | "removed";

/** The letter and color a status uses, as `FileStatus::letter` and `::color`. */
function statusMark(status: FileStatus): { letter: string; color: string } {
  switch (status) {
    case "modified":
      return { letter: "M", color: "warning" };
    case "added":
      return { letter: "A", color: "success" };
    case "deleted":
      return { letter: "D", color: "error" };
    case "renamed":
      return { letter: "R", color: "warning" };
    case "untracked":
      return { letter: "U", color: "success" };
  }
}

export interface DiffLine {
  kind: LineKind;
  text: string;
}

export interface FileDiff {
  path: string;
  /** Where it came from, for a rename. */
  oldPath?: string;
  status: FileStatus;
  additions: number;
  deletions: number;
  binary: boolean;
  lines: DiffLine[];
}

/** One colored run of a diff line. */
interface HighlightSpan {
  start: number;
  end: number;
  color: string;
}

/** The colored runs of a file's lines, cached: a diff re-drawn every frame is
 * highlighted once. */
const diffHighlightCache = new Map<string, HighlightSpan[][]>();

function highlightsOf(
  path: string,
  lines: DiffLine[],
  syntax: SyntaxColors,
): HighlightSpan[][] {
  const key = `${path}\u0000${lines.map((line) => line.kind + line.text).join("\u0001")}`;
  const cached = diffHighlightCache.get(key);
  if (cached) return cached;
  let spans: HighlightSpan[][] = [];
  try {
    spans = JSON.parse(
      Backend.highlightDiff(
        path,
        JSON.stringify(lines.map((line) => ({ kind: line.kind, text: line.text }))),
        JSON.stringify(syntax),
      ),
    );
  } catch {
    spans = [];
  }
  if (diffHighlightCache.size > 32) diffHighlightCache.clear();
  diffHighlightCache.set(key, spans);
  return spans;
}

/** A line's text, one `<Text>` span per colored run. */
function LineText(props: {
  text: string;
  spans: HighlightSpan[];
  colors: ThemeColors;
  font: string;
  fallback: string;
}) {
  const base = {
    fontSize: 11.5,
    lineHeight: 17,
    fontFamily: props.font,
    color: props.fallback,
  };
  if (props.spans.length === 0) {
    return <Text style={base}>{props.text.length === 0 ? " " : props.text}</Text>;
  }
  const children: any[] = [];
  let cursor = 0;
  for (const span of props.spans) {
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

/** One line: its sign, then its text, on the background its kind uses. */
function DiffLineView(props: {
  line: DiffLine;
  colors: ThemeColors;
  font: string;
  spans: HighlightSpan[];
}) {
  const colors = props.colors;
  const line = props.line;
  const sign =
    line.kind === "added" ? "+" : line.kind === "removed" ? "−" : line.kind === "context" ? " " : "";
  const background =
    line.kind === "hunk"
      ? colors.infoBackground
      : line.kind === "added"
        ? colors.successBackground
        : line.kind === "removed"
          ? colors.errorBackground
          : undefined;
  const textColor =
    line.kind === "hunk" || line.kind === "context" ? colors.textMuted : colors.text;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "flex-start",
        backgroundColor: background,
      }}
    >
      <View style={{ flexShrink: 0, width: 16, alignItems: "center" }}>
        <Text style={{ fontSize: 11.5, color: colors.textPlaceholder }}>{sign}</Text>
      </View>
      <View style={{ flex: 1, minWidth: 0, paddingRight: 6 }}>
        <LineText
          text={line.text.length === 0 ? " " : line.text.replace(/\t/g, "    ")}
          spans={props.spans}
          colors={colors}
          font={props.font}
          fallback={textColor}
        />
      </View>
    </View>
  );
}

/** One file: its header, and its lines when expanded. */
function FileBlock(props: {
  file: FileDiff;
  colors: ThemeColors;
  syntax: SyntaxColors;
  font: string;
  expanded: boolean;
  onToggle: () => void;
}) {
  const colors = props.colors;
  const mark = statusMark(props.file.status);
  const slash = props.file.path.lastIndexOf("/");
  const directory = slash >= 0 ? props.file.path.slice(0, slash + 1) : "";
  const name = slash >= 0 ? props.file.path.slice(slash + 1) : props.file.path;
  const hidden = props.file.lines.length - MAX_LINES_PER_FILE;
  const shown = props.file.lines.slice(0, MAX_LINES_PER_FILE);
  // Highlighted only when the block is open: a closed one costs nothing.
  const highlights = props.expanded ? highlightsOf(props.file.path, shown, props.syntax) : [];
  return (
    <View style={{ flexDirection: "column" }}>
      <View
        style={{
          height: 28,
          paddingHorizontal: 8,
          gap: 6,
          borderRadius: 5,
          flexDirection: "row",
          alignItems: "center",
          cursor: "pointer",
        }}
        onPress={props.onToggle}
      >
        <Icon
          name={props.expanded ? "ChevronDown" : "ChevronRight"}
          colors={colors}
          size="xsmall"
          color="muted"
        />
        <View style={{ flexShrink: 0, width: 12 }}>
          <Text
            style={{
              fontSize: 11,
              fontWeight: "500",
              color:
                mark.color === "warning"
                  ? colors.warning
                  : mark.color === "success"
                    ? colors.success
                    : colors.error,
            }}
          >
            {mark.letter}
          </Text>
        </View>
        <View style={{ flex: 1, minWidth: 0, flexDirection: "row", gap: 4, overflow: "hidden" }}>
          <Text style={{ flexShrink: 0, fontSize: LABEL_SIZE.small, color: colors.text }}>
            {name}
          </Text>
          <Text
            style={{
              minWidth: 0,
              fontSize: 11,
              color: colors.textPlaceholder,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {directory}
          </Text>
        </View>
        {props.file.additions > 0 ? (
          <Text style={{ fontSize: 11, color: colors.success }}>+{props.file.additions}</Text>
        ) : null}
        {props.file.deletions > 0 ? (
          <Text style={{ fontSize: 11, color: colors.error }}>−{props.file.deletions}</Text>
        ) : null}
      </View>

      {props.expanded ? (
        props.file.binary ? (
          <View style={{ paddingLeft: 28, paddingVertical: 4 }}>
            <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>Binary file</Text>
          </View>
        ) : props.file.lines.length === 0 ? (
          <View style={{ paddingLeft: 28, paddingVertical: 4 }}>
            <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>No text changes</Text>
          </View>
        ) : (
          <View
            style={{
              marginHorizontal: 4,
              marginBottom: 6,
              paddingVertical: 2,
              borderRadius: 4,
              overflow: "hidden",
              backgroundColor: colors.editorBackground,
              borderWidth: 1,
              borderColor: colors.borderVariant,
            }}
          >
            {shown.map((line, index) => (
              <DiffLineView
                line={line}
                colors={colors}
                font={props.font}
                spans={highlights[index] ?? []}
              />
            ))}
            {hidden > 0 ? (
              <View style={{ paddingHorizontal: 16, paddingVertical: 4 }}>
                <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
                  {hidden} more lines not shown
                </Text>
              </View>
            ) : null}
          </View>
        )
      ) : null}
    </View>
  );
}

export function DiffPanel(props: {
  colors: ThemeColors;
  files: FileDiff[];
  expanded: Record<string, boolean>;
  font: string;
  /** The code colors; the dark palette unless the theme says otherwise. */
  syntax?: SyntaxColors;
  loading: boolean;
  error?: string;
  onToggleFile: (path: string) => void;
}) {
  const colors = props.colors;
  if (props.error) {
    return (
      <View style={{ padding: 12 }}>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.error }}>{props.error}</Text>
      </View>
    );
  }
  if (props.loading) {
    return (
      <View style={{ padding: 12 }}>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
          Reading the changes…
        </Text>
      </View>
    );
  }
  if (props.files.length === 0) {
    return (
      <View style={{ padding: 12 }}>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
          No changes
        </Text>
      </View>
    );
  }
  return (
    <Scroll style={{ flex: 1, minHeight: 0, paddingHorizontal: 4 }}>
      {props.files.map((file) => (
        <FileBlock
          file={file}
          colors={colors}
          syntax={props.syntax ?? SYNTAX_DARK}
          font={props.font}
          expanded={props.expanded[file.path] ?? false}
          onToggle={() => props.onToggleFile(file.path)}
        />
      ))}
    </Scroll>
  );
}
