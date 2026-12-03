// What the diff highlighter returns for a small Rust change, drawn as the
// spans it produces: the test reads the colors back.
import { mount, Text, View } from "nsh";
import { SYNTAX_DARK } from "../lib/theme";
import { Backend } from "pi-gpui-native";

// A hunk header, a context line, a removed line and an added line.
const LINES = [
  { kind: "hunk", text: "@@ -1,2 +1,2 @@" },
  { kind: "context", text: "fn main() {" },
  { kind: "removed", text: "    let a = 1;" },
  { kind: "added", text: '    let b = "two";' },
];

const spans = JSON.parse(
  Backend.highlightDiff("src/main.rs", JSON.stringify(LINES), JSON.stringify(SYNTAX_DARK)),
) as { start: number; end: number; color: string }[][];

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`lines:${spans.length}`}</Text>
      <Text>{`hunk:${spans[0]?.length ?? 0}`}</Text>
      <Text>{`context:${spans[1]?.length ?? 0}`}</Text>
      {spans.slice(1).map((runs, index) =>
        runs.map((span) => (
          <Text style={{ color: span.color }}>
            {LINES[index + 1].text.slice(span.start, span.end)}
          </Text>
        )),
      )}
    </View>
  );
}

mount(Probe);
