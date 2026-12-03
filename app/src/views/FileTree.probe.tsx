// What the file tree gets for a real folder: each entry's git mark and the
// lines it added and removed, drawn so the test can read them back.
import { mount, Text, View } from "nsh";
import { Backend } from "pi-gpui-native";

// The app's own folder: a git work tree, and a folder inside it whose files
// the tree marks.
const WORKSPACE = "/Users/sternelee/www/github/pi-gpui";
const FOLDER = "/Users/sternelee/www/github/pi-gpui/app/src/views";

const root = JSON.parse(Backend.directory(WORKSPACE, WORKSPACE)) as {
  name: string;
  isDir: boolean;
  status?: string;
}[];
const folder = JSON.parse(Backend.directory(FOLDER, WORKSPACE)) as {
  name: string;
  status?: string;
  additions: number;
  deletions: number;
}[];

function Probe() {
  const marked = root.filter((entry) => entry.status);
  const untracked = folder.filter((entry) => entry.status === "untracked");
  return (
    <View style={{ flex: 1 }}>
      <Text>{`root:${root.length}`}</Text>
      <Text>{`marked:${marked.length}`}</Text>
      {marked.map((entry) => (
        <Text>{`${entry.name}|${entry.status}`}</Text>
      ))}
      <Text>{`untracked:${untracked.length}`}</Text>
      {untracked.slice(0, 3).map((entry) => (
        <Text>{`${entry.name}|+${entry.additions}`}</Text>
      ))}
    </View>
  );
}

mount(Probe);
