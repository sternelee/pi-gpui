// What the session tree gets for a session with a fork: each line's kind, its
// connectors, and whether it is on the active path.
import { mount, Text, View } from "nsh";
import { Backend } from "pi-gpui-native";

const SESSION = "/Users/sternelee/.octet/sessions/treeprobe0001/tree-probe.jsonl";

const lines = JSON.parse(Backend.sessionTree(SESSION)) as {
  kind: string;
  text: string;
  gutter: string[];
  active: boolean;
  current: boolean;
}[];

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`lines:${lines.length}`}</Text>
      <Text>{`current:${lines.filter((line) => line.current).length}`}</Text>
      <Text>{`active:${lines.filter((line) => line.active).length}`}</Text>
      <Text>{`forks:${lines.filter((line) => line.gutter[line.gutter.length - 1] === "corner").length}`}</Text>
      {lines.map((line) => (
        <Text>{`${line.kind}|${line.gutter.join(",")}|${line.active ? "a" : "-"}|${line.text.slice(0, 24)}`}</Text>
      ))}
    </View>
  );
}

mount(Probe);
