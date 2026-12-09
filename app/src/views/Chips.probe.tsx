// The two chips under the message field: picking a model, and picking the
// level it thinks at. The real catalogs and levels come from octet; here they
// are fixed, so the drawing and the callbacks can be read back.
import { mount, signal, Text, View } from "nsh";
import { AYU_DARK } from "../lib/theme";
import { matching, runsOnEnter, typedQuery, type SlashCommand } from "../lib/slash";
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
  const modelId = signal("alpha-1");
  const thinkingValue = signal("none");
  const thinkingOpen = signal(false);
  const pickerOpen = signal(false);
  const picked = signal("");
  const text = signal("");
  const sent = signal("");

  // What the app shows for the text: the rows a `/name` matches.
  const matches = (): SlashCommand[] => {
    const query = typedQuery(text());
    return query === undefined ? [] : matching(query);
  };
  const accept = (command: SlashCommand) => {
    if (runsOnEnter(command)) {
      text.set("");
      sent.set(`slash:${command.name}`);
    } else {
      text.set(`/${command.name} `);
    }
  };

  return (
    <View style={{ flex: 1 }}>
      <Text>{`picked:${picked()}`}</Text>
      <Text>{`text:${text()}`}</Text>
      <Text>{`sent:${sent()}`}</Text>
      <Text>{`rows:${matches().map((command) => command.name).join(",")}`}</Text>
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
        model={MODELS.find((model) => model.id === modelId())?.name ?? ""}
        modelId={modelId()}
        thinking={LEVELS.find((level) => level.value === thinkingValue())?.label}
        thinkingLevels={LEVELS}
        thinkingValue={thinkingValue()}
        thinkingOpen={thinkingOpen()}
        onToggleThinking={() => thinkingOpen.set(!thinkingOpen())}
        onPickThinking={(value) => {
          thinkingValue.set(value);
          picked.set(`thinking:${value}`);
        }}
        slashCommands={matches()}
        slashHighlight={0}
        onPickSlash={accept}
        usage={0}
        usageDetail={{}}
        usageOpen={false}
        onToggleUsage={() => {}}
        models={MODELS}
        pluginCommands={[]}
        onRunPluginCommand={() => {}}
        pickerOpen={pickerOpen()}
        onTogglePicker={() => pickerOpen.set(!pickerOpen())}
        onPickModel={(id) => {
          modelId.set(id);
          picked.set(`model:${id}`);
        }}
        canCompact={false}
        compacting={false}
        onChangeText={(value) => text.set(value)}
        onSubmit={() => sent.set(`message:${text()}`)}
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
