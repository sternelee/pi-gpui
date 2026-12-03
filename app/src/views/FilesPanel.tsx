// The files panel: the workspace's tree, with git's marks on it. Matches
// `render_rows` in `src/file_tree.rs`.

import { Scroll, Text, View } from "nsh";
import { Icon } from "../ui/icons";
import { LABEL_SIZE, type Color, type ThemeColors } from "../lib/theme";

/** The height of a tree row, as `ROW_HEIGHT` in `src/file_tree.rs`. */
const ROW_HEIGHT = 24;
/** How far one depth level moves a row, as `INDENT`. */
const INDENT = 14;

export type FileStatus = "modified" | "added" | "deleted" | "renamed" | "untracked";

/** The color a status draws its name in, as `FileStatus::color`. */
function statusColor(status: FileStatus): Color {
  switch (status) {
    case "modified":
    case "renamed":
      return "warning";
    case "added":
    case "untracked":
      return "success";
    case "deleted":
      return "error";
  }
}

/** The letter git shows for a status. */
function statusLetter(status: FileStatus): string {
  switch (status) {
    case "modified":
      return "M";
    case "added":
      return "A";
    case "deleted":
      return "D";
    case "renamed":
      return "R";
    case "untracked":
      return "U";
  }
}

export interface FileEntry {
  path: string;
  name: string;
  isDir: boolean;
  depth: number;
  expanded: boolean;
  /** Git's mark, when the file changed. */
  status?: FileStatus;
  /** Lines added and removed, for a changed text file. */
  additions?: number;
  deletions?: number;
  /** Git ignores it: drawn faint. */
  ignored?: boolean;
}

/** One row: the disclosure, the icon, the name, and git's marks. */
function FileRow(props: {
  entry: FileEntry;
  colors: ThemeColors;
  selected: boolean;
  onPress: () => void;
}) {
  const colors = props.colors;
  const entry = props.entry;
  const color: Color = entry.ignored ? "placeholder" : entry.status ? statusColor(entry.status) : "default";
  return (
    <View
      style={{
        height: ROW_HEIGHT,
        paddingLeft: 8 + entry.depth * INDENT,
        paddingRight: 8,
        gap: 4,
        borderRadius: 4,
        flexDirection: "row",
        alignItems: "center",
        cursor: "pointer",
        backgroundColor: props.selected ? colors.ghostElementSelected : "transparent",
      }}
      onPress={props.onPress}
    >
      {entry.isDir ? (
        <Icon
          name={entry.expanded ? "ChevronDown" : "ChevronRight"}
          colors={colors}
          size="xsmall"
          color="muted"
        />
      ) : (
        <View style={{ width: 12 }} />
      )}
      <Icon
        name={entry.isDir ? (entry.expanded ? "FolderOpen" : "Folder") : "File"}
        colors={colors}
        size="small"
        color="muted"
      />
      <Text
        style={{
          flex: 1,
          minWidth: 0,
          fontSize: LABEL_SIZE.small,
          color:
            color === "default"
              ? colors.text
              : color === "warning"
                ? colors.warning
                : color === "success"
                  ? colors.success
                  : color === "error"
                    ? colors.error
                    : colors.textPlaceholder,
          numberOfLines: 1,
          textOverflow: "ellipsis",
        }}
      >
        {entry.name}
      </Text>
      {entry.additions ? (
        <Text style={{ fontSize: 11, color: colors.success }}>+{entry.additions}</Text>
      ) : null}
      {entry.deletions ? (
        <Text style={{ fontSize: 11, color: colors.error }}>-{entry.deletions}</Text>
      ) : null}
      {entry.status ? (
        <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>
          {statusLetter(entry.status)}
        </Text>
      ) : null}
    </View>
  );
}

export function FilesPanel(props: {
  colors: ThemeColors;
  entries: FileEntry[];
  selected?: string;
  error?: string;
  refreshing: boolean;
  onOpen: (path: string) => void;
}) {
  const colors = props.colors;
  if (props.error) {
    return (
      <View style={{ padding: 12 }}>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.error }}>{props.error}</Text>
      </View>
    );
  }
  if (props.entries.length === 0) {
    return (
      <View style={{ padding: 12 }}>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textPlaceholder }}>
          {props.refreshing ? "Reading the workspace…" : "No files"}
        </Text>
      </View>
    );
  }
  return (
    <Scroll style={{ flex: 1, minHeight: 0, paddingHorizontal: 4 }}>
      {props.entries.map((entry) => (
        <FileRow
          entry={entry}
          colors={colors}
          selected={entry.path === props.selected}
          onPress={() => props.onOpen(entry.path)}
        />
      ))}
    </Scroll>
  );
}
