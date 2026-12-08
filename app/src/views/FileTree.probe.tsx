// The files panel with git's marks and line counts, drawn from a fixed set of
// entries so the test never depends on this work tree's own state. The git
// plumbing that produces these numbers is tested in
// `crates/pi-core/src/file_tree.rs`.
import { mount, Text, View } from "nsh";
import { AYU_DARK } from "../lib/theme";
import { FilesPanel, type FileEntry } from "./FilesPanel";

const ENTRIES: FileEntry[] = [
  {
    path: "/project/app",
    name: "app",
    isDir: true,
    depth: 0,
    expanded: false,
    status: "modified",
  },
  {
    path: "/project/crates",
    name: "crates",
    isDir: true,
    depth: 0,
    expanded: true,
    status: "modified",
  },
  {
    path: "/project/app/main.rs",
    name: "main.rs",
    isDir: false,
    depth: 1,
    expanded: false,
    status: "modified",
    additions: 3,
    deletions: 1,
  },
  {
    path: "/project/notes.md",
    name: "notes.md",
    isDir: false,
    depth: 0,
    expanded: false,
    status: "untracked",
    additions: 2,
  },
  {
    path: "/project/target",
    name: "target",
    isDir: true,
    depth: 0,
    expanded: false,
    ignored: true,
  },
];

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`entries:${ENTRIES.length}`}</Text>
      <FilesPanel
        colors={AYU_DARK}
        entries={ENTRIES}
        refreshing={false}
        onOpen={() => {}}
      />
    </View>
  );
}

mount(Probe);
