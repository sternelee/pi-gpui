// What a tool call's links become: the result's own sessionLinks, checked so
// each says whether it can open.
import { mount, Text, View } from "nsh";
import { Backend } from "pi-gpui-native";

// A real session of a project the sidebar lists.
const SESSION = "/Users/sternelee/.octet/sessions/7651d0b538ea9f09/1795426667-283683000-62751-0001.jsonl";

// A tool result that names it, as a pi extension would.
const details = {
  piGpui: { sessionLinks: [{ file: SESSION, label: "the subagent" }] },
};
const links = JSON.parse(Backend.sessionLinks("task", "{}", JSON.stringify(details))) as {
  file: string;
  label?: string;
  state: { kind: string; title?: string; workspace?: string; short?: string };
}[];

// A file that does not exist says why it cannot open.
const missing = JSON.parse(
  Backend.sessionLinks(
    "task",
    "{}",
    JSON.stringify({ piGpui: { sessionLinks: ["/tmp/not-a-session.jsonl"] } }),
  ),
) as { state: { kind: string; short?: string } }[];

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`links:${links.length}`}</Text>
      {links.map((link) => (
        <Text>{`${link.label ?? "-"}|${link.state.kind}|${link.state.title ?? link.state.short ?? "-"}`}</Text>
      ))}
      <Text>{`missing:${missing[0]?.state.kind ?? "none"}|${missing[0]?.state.short ?? "-"}`}</Text>
    </View>
  );
}

mount(Probe);
