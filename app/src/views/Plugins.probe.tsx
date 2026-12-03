// What the plugin host finds and what a plugin answers: the test reads the
// catalog back, runs a command, and waits for the reply.
import { mount, Text, View } from "nsh";
import { Plugins } from "pi-gpui-native";

const plugins = new Plugins();
const catalog = JSON.parse(plugins.catalog()) as {
  commands: { id: string; title: string; inComposer: boolean; keybinding?: string }[];
  settings: { key: string; title: string; kind: { type: string } }[];
  errors: string[];
};

// Run the command, then wait for the plugin to answer: the process needs real
// time, so the wait is a promise, not a loop.
const runError = plugins.runCommand("hello.greet", "", "");
const reply = await new Promise<string>((resolve) => {
  let attempts = 0;
  const tick = () => {
    const events = JSON.parse(plugins.drain()) as { kind: string; message?: any }[];
    for (const event of events) {
      if (event.kind === "record" && event.message?.method === "status.set") {
        resolve(event.message.params.text);
        return;
      }
    }
    attempts += 1;
    if (attempts > 60) {
      resolve("");
      return;
    }
    setTimeout(tick, 50);
  };
  tick();
});

function Probe() {
  return (
    <View style={{ flex: 1 }}>
      <Text>{`commands:${catalog.commands.length}`}</Text>
      <Text>{`settings:${catalog.settings.length}`}</Text>
      <Text>{`errors:${catalog.errors.length}`}</Text>
      {catalog.commands.map((command) => (
        <Text>{`${command.id}|${command.title}|${command.inComposer ? "composer" : "-"}`}</Text>
      ))}
      {catalog.settings.map((setting) => (
        <Text>{`${setting.key}|${setting.title}|${setting.kind.type}`}</Text>
      ))}
      <Text>{`run:${runError === "" ? "ok" : runError}`}</Text>
      <Text>{`reply:${reply}`}</Text>
    </View>
  );
}

mount(Probe);
