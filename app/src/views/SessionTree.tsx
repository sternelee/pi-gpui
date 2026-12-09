// The session tree: every branch of a session, flattened into lines with the
// connectors that show where it forks. Matches `render_tree` and
// `render_tree_line` in `src/chat/overlays.rs`.

import { keymap, Scroll, Text, View } from "nsh";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** The height of a tree line, as `TREE_LINE_HEIGHT`. */
const LINE_HEIGHT = 26;
/** The width of one gutter column, as `TREE_GUTTER_WIDTH`. */
const GUTTER_WIDTH = 14;

export type NodeKind = "user" | "assistant" | "compaction" | "branchSummary";
export type Gutter = "pipe" | "blank" | "tee" | "corner";

export interface TreeLine {
  id: string;
  parent?: string;
  kind: NodeKind;
  text: string;
  gutter: Gutter[];
  /** On the path from the root to the current position. */
  active: boolean;
  /** The current position. */
  current: boolean;
  label?: string;
  index: number;
}

/** One column of the drawing to the left of a line. */
function GutterCell(props: { cell: Gutter; colors: ThemeColors }) {
  const colors = props.colors;
  const middle = LINE_HEIGHT / 2;
  const vertical = (height: number) => (
    <View
      style={{
        position: "absolute",
        left: 7,
        top: 0,
        width: 1,
        height,
        backgroundColor: colors.border,
      }}
    />
  );
  const horizontal = (
    <View
      style={{
        position: "absolute",
        left: 7,
        top: middle,
        width: GUTTER_WIDTH - 7,
        height: 1,
        backgroundColor: colors.border,
      }}
    />
  );
  return (
    <View style={{ position: "relative", flexShrink: 0, width: GUTTER_WIDTH, height: LINE_HEIGHT }}>
      {props.cell === "pipe" ? vertical(LINE_HEIGHT) : null}
      {props.cell === "tee" ? (
        <>
          {vertical(LINE_HEIGHT)}
          {horizontal}
        </>
      ) : null}
      {props.cell === "corner" ? (
        <>
          {vertical(middle)}
          {horizontal}
        </>
      ) : null}
    </View>
  );
}

/** The dot at a line: a ring for the current position, filled when active. */
function Dot(props: { line: TreeLine; colors: ThemeColors }) {
  const colors = props.colors;
  const kindColor =
    props.line.kind === "user"
      ? colors.textAccent
      : props.line.kind === "assistant"
        ? colors.textMuted
        : colors.warning;
  if (props.line.current) {
    return (
      <View
        style={{
          width: 10,
          height: 10,
          borderRadius: 5,
          borderWidth: 2,
          borderColor: colors.textAccent,
          backgroundColor: colors.elevatedSurfaceBackground,
        }}
      />
    );
  }
  if (props.line.active) {
    return (
      <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: kindColor }} />
    );
  }
  return (
    <View
      style={{
        width: 8,
        height: 8,
        borderRadius: 4,
        borderWidth: 1,
        borderColor: kindColor,
      }}
    />
  );
}

/** What a line says: its text, shortened, or what kind of entry it is. */
function lineText(line: TreeLine): string {
  const oneLine = (text: string, max: number) => {
    const flat = text.replace(/\s+/g, " ").trim();
    return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
  };
  switch (line.kind) {
    case "compaction":
      return "Context compacted";
    case "branchSummary":
      return `Branch summary: ${oneLine(line.text, 160)}`;
    default:
      return oneLine(line.text, 200);
  }
}

/** One line of the tree. */
function TreeRow(props: {
  line: TreeLine;
  colors: ThemeColors;
  selected: boolean;
  onSelect: () => void;
}) {
  const colors = props.colors;
  const line = props.line;
  const textColor = !line.active
    ? colors.textPlaceholder
    : line.kind === "user"
      ? colors.text
      : colors.textMuted;
  return (
    <View
      style={{
        height: LINE_HEIGHT,
        paddingHorizontal: 6,
        borderRadius: 5,
        flexDirection: "row",
        alignItems: "center",
        cursor: "pointer",
        backgroundColor: props.selected ? colors.elementActive : "transparent",
      }}
      onPress={props.onSelect}
    >
      {line.gutter.map((cell, index) => (
        <GutterCell cell={cell} colors={colors} />
      ))}
      <View style={{ width: 14, flexShrink: 0, alignItems: "center", justifyContent: "center" }}>
        <Dot line={line} colors={colors} />
      </View>
      <View style={{ width: 6, flexShrink: 0 }} />
      {line.kind === "user" ? (
        <View style={{ flexShrink: 0, marginRight: 6 }}>
          <Text
            style={{
              fontSize: 11,
              color: line.active ? colors.textAccent : colors.textPlaceholder,
            }}
          >
            You
          </Text>
        </View>
      ) : null}
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text
          style={{
            fontSize: LABEL_SIZE.small,
            color: textColor,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
        >
          {lineText(line)}
        </Text>
      </View>
      {line.label ? (
        <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{line.label}</Text>
      ) : null}
    </View>
  );
}

/** A key hint at the foot of the panel. */
function Hint(props: { keys: string; label: string; colors: ThemeColors }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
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
      <Text style={{ fontSize: 11, color: props.colors.textPlaceholder }}>{props.label}</Text>
    </View>
  );
}

/** The line of entries under the header: how many, and how many branches. */
function subtitleOf(lines: TreeLine[]): string {
  const branchPoints = lines.filter((line) => line.gutter[line.gutter.length - 1] === "corner")
    .length;
  if (branchPoints === 0) return `${lines.length} entries, no branches`;
  if (branchPoints === 1) return `${lines.length} entries, 1 branch point`;
  return `${lines.length} entries, ${branchPoints} branch points`;
}

/** What the selected line is, named as the tree names it. */
function previewTitleOf(line: TreeLine | undefined): string {
  if (!line) return "";
  if (line.kind === "user") return "Your message";
  if (line.kind === "assistant") return "Answer";
  if (line.kind === "compaction") return "Compaction summary";
  return "Branch summary";
}

/** What the selected line says, cut to what the preview shows. */
function previewTextOf(line: TreeLine | undefined): string {
  if (!line) return "";
  return line.text.length > 3000 ? `${line.text.slice(0, 3000)}…` : line.text;
}

export function SessionTree(props: {
  colors: ThemeColors;
  lines: TreeLine[];
  selected: number;
  loading: boolean;
  onSelect: (index: number) => void;
  onClose: () => void;
}) {
  // A component runs once; only what it writes in its elements follows its
  // props. So every line below reads `props` itself, and the work behind a
  // value is a function called from there.
  const colors = props.colors;
  return (
    <View
      style={{
        flex: 1,
        minHeight: 0,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: colors.editorBackground,
      }}
    >
      <View
        style={{
          width: 760,
          maxHeight: "90%",
          borderRadius: 10,
          borderWidth: 1,
          borderColor: colors.border,
          backgroundColor: colors.elevatedSurfaceBackground,
          overflow: "hidden",
        }}
      >
        {/* The header: what this is, how many branches, and how to close it. */}
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 8,
            paddingHorizontal: 16,
            paddingVertical: 10,
            borderBottomWidth: 1,
            borderBottomColor: colors.borderVariant,
          }}
        >
          <Text style={{ fontSize: LABEL_SIZE.medium, fontWeight: "500", color: colors.text }}>
            Session tree
          </Text>
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>{subtitleOf(props.lines)}</Text>
          <View style={{ flex: 1 }} />
          <Hint keys="Esc" label="Close" colors={colors} />
        </View>

        {/* The lines. */}
        {props.loading ? (
          <View style={{ paddingVertical: 40, alignItems: "center" }}>
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
              Loading the session tree…
            </Text>
          </View>
        ) : props.lines.length === 0 ? (
          <View style={{ paddingVertical: 40, alignItems: "center" }}>
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
              Nothing here yet: send a message first.
            </Text>
          </View>
        ) : (
          <Scroll style={{ maxHeight: 420, padding: 6 }}>
            {props.lines.map((line) => (
              <TreeRow
                line={line}
                colors={colors}
                selected={line.index === props.selected}
                onSelect={() => props.onSelect(line.index)}
              />
            ))}
          </Scroll>
        )}

        {/* What the selected line says. */}
        {props.lines[props.selected] ? (
          <View
            style={{
              maxHeight: 150,
              gap: 4,
              paddingHorizontal: 16,
              paddingVertical: 10,
              borderTopWidth: 1,
              borderTopColor: colors.borderVariant,
            }}
          >
            <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
              {previewTitleOf(props.lines[props.selected])}
            </Text>
            <Scroll style={{ maxHeight: 110 }}>
              <Text style={{ fontSize: 13, lineHeight: 19, color: colors.text }}>
                {previewTextOf(props.lines[props.selected])}
              </Text>
            </Scroll>
          </View>
        ) : null}

        {/* The keys. */}
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            gap: 14,
            paddingHorizontal: 16,
            paddingVertical: 8,
            borderTopWidth: 1,
            borderTopColor: colors.borderVariant,
          }}
        >
          <Hint keys="↑↓" label="Move" colors={colors} />
          <Hint keys="Enter" label="Go here" colors={colors} />
          <Hint keys="Esc" label="Close" colors={colors} />
        </View>
      </View>
    </View>
  );
}

/** The tree's keys, bound while it is open: `enter` goes to the selected entry,
 * `alt-enter` goes there with a summary of the branch left behind, and
 * `cmd-enter` forks it. `src/chat.rs` binds them in the tree's key context;
 * here they are bound while the tree is drawn, and taken from the message
 * field that still has the focus (`overFocused`). */
export function TreeShortcuts(props: {
  onGo: () => void;
  onGoSummary: () => void;
  onFork: () => void;
}) {
  keymap.bind("enter", () => props.onGo(), { overFocused: true });
  keymap.bind("alt+enter", () => props.onGoSummary(), { overFocused: true });
  keymap.bind("mod+enter", () => props.onFork(), { overFocused: true });
  return null;
}
