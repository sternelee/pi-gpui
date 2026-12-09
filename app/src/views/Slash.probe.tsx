// The slash menu over the message field: typing `/` lists the commands, Enter
// runs the lit one or completes it, Tab always completes it, Escape closes the
// menu without touching the text. What the app would do with them is printed,
// so a test can read the choice back.
import { keymap, mount, signal, Text, View } from "nsh";
import { AYU_DARK } from "../lib/theme";
import {
  completion,
  matching,
  runsOnEnter,
  typedQuery,
  type SlashCommand,
} from "../lib/slash";
import { Composer } from "./Composer";

const MODELS = [
  { id: "alpha-1", name: "Alpha 1", provider: "acme" },
  { id: "beta-2", name: "Beta 2", provider: "acme" },
];
const LEVELS = [
  { label: "Off", value: "none" },
  { label: "High", value: "high" },
];

function Probe() {
  const text = signal("");
  const highlight = signal(0);
  const dismissed = signal<string | undefined>(undefined);
  const sent = signal("");

  const matches = (): SlashCommand[] => {
    if (dismissed() === text()) return [];
    const query = typedQuery(text());
    return query === undefined ? [] : matching(query);
  };
  const accept = (command: SlashCommand) => {
    dismissed.set(undefined);
    highlight.set(0);
    if (runsOnEnter(command)) {
      text.set("");
      sent.set(`slash:${command.name}`);
    } else {
      text.set(completion(command));
    }
  };
  const lit = (): SlashCommand | undefined => {
    const found = matches();
    return found[Math.min(highlight(), found.length - 1)];
  };
  const move = (delta: number) => {
    const count = matches().length;
    if (count === 0) return;
    highlight.set((highlight() + delta + count) % count);
  };
  const submit = () => {
    const command = lit();
    if (command) {
      accept(command);
      return;
    }
    const body = text().trim();
    if (body.length === 0) return;
    text.set("");
    sent.set(`message:${body}`);
  };

  // The app's own bindings, so the keys reach the menu while the field has the
  // focus: up and down move the light and tab completes, letting the key go on
  // as they do; escape is the menu's own while it is open, so it takes it.
  keymap.bind(
    {
      up: () => move(-1),
      down: () => move(1),
      tab: () => {
        const command = lit();
        if (command) text.set(completion(command));
      },
    },
    { when: "always", passThrough: true },
  );
  keymap.bind(
    {
      escape: () => {
        if (matches().length > 0) dismissed.set(text());
      },
    },
    { when: "always" },
  );

  return (
    <View style={{ flex: 1 }}>
      <Text>{`rows:${matches().map((command) => command.name).join(",")}`}</Text>
      <Text>{`lit:${lit()?.name ?? ""}`}</Text>
      <Text>{`text:${text()}`}</Text>
      <Text>{`sent:${sent()}`}</Text>
      <Composer
        colors={AYU_DARK}
        font="System"
        text={text()}
        placeholder="Describe a task."
        focused={false}
        ready={true}
        running={false}
        pending={false}
        wide={false}
        model="Alpha 1"
        modelId="alpha-1"
        thinking="Off"
        thinkingLevels={LEVELS}
        thinkingValue="none"
        thinkingOpen={false}
        onToggleThinking={() => {}}
        onPickThinking={() => {}}
        slashCommands={matches()}
        slashHighlight={highlight()}
        onPickSlash={accept}
        usage={0}
        usageDetail={{}}
        usageOpen={false}
        onToggleUsage={() => {}}
        models={MODELS}
        pluginCommands={[]}
        onRunPluginCommand={() => {}}
        pickerOpen={false}
        onTogglePicker={() => {}}
        onPickModel={() => {}}
        canCompact={false}
        compacting={false}
        onChangeText={(value) => {
          text.set(value);
          highlight.set(0);
        }}
        onSubmit={submit}
        onStop={() => {}}
        onAskAgain={() => {}}
        onCompact={() => {}}
        attachments={[]}
        onRemoveAttachment={() => {}}
      />
    </View>
  );
}

mount(Probe);
