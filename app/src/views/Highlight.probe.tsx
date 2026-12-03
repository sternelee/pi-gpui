// What the highlighter returns for a small TypeScript block, drawn as the
// spans it produces: the test reads the colors back.
import { mount, Text, View } from "nsh";
import { AYU_DARK, SYNTAX_DARK } from "../lib/theme";
import { Backend } from "pi-gpui-native";

const CODE = "let x = 1;\nconst y = \"two\";\n";
const spans = JSON.parse(
  Backend.highlight(CODE, "ts", JSON.stringify(SYNTAX_DARK)),
) as { start: number; end: number; color: string }[];

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`spans:${spans.length}`}</Text>
      {spans.slice(0, 6).map((span) => (
        <Text style={{ color: span.color }}>{CODE.slice(span.start, span.end)}</Text>
      ))}
    </View>
  );
}

mount(Probe);
