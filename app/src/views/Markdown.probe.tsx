// The fixture the Markdown test opens: one message with every block kind.
import { mount, View } from "nsh";
import { Markdown, type Block } from "./Markdown";
import { AYU_DARK, SYNTAX_DARK } from "../lib/theme";
import { Backend } from "pi-gpui-native";

const SOURCE = `# Title

Body text.

- First
- Second

\`\`\`ts
let x = 1;
\`\`\`

> Quoted.

| a | b |
| - | - |
| 1 | 2 |
`;

function Probe() {
  const blocks = JSON.parse(Backend.markdown(SOURCE)) as Block[];
  return (
    <View style={{ flex: 1 }}>
      <Markdown
        blocks={blocks}
        colors={AYU_DARK}
        syntax={SYNTAX_DARK}
        font="Menlo"
        size={14}
        lineHeight={21}
      />
    </View>
  );
}

mount(Probe);
