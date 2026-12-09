// The settings page's plugin section, drawn from a fixed catalog so the test
// never depends on the plugins installed on this machine. What it writes is
// shown as it happens: the page reports each change by `<plugin>.<key>`.
import { mount, signal, Text, View } from "nsh";
import { AYU_DARK } from "../lib/theme";
import { SettingsPage, type SettingsState } from "./SettingsPage";

const STATE: SettingsState = {
  theme: "Ayu Dark",
  uiFont: ".SystemUIFont",
  agentSize: 15,
  codeFont: "Lilex",
  codeSize: 12,
  settingsPath: "/tmp/settings.json",
  dataDirectory: "/tmp/pi-gpui",
  appVersion: "0.2.17",
  octetVersion: "0.1.0",
  pluginCount: 0,
  installedExtensions: [],
  officialExtensions: [],
  pluginSettings: [
    {
      key: "loud",
      pluginId: "hello",
      title: "Loud",
      description: "Shout it",
      kind: { type: "toggle" },
      default: false,
    },
    {
      key: "greeting",
      pluginId: "hello",
      title: "Greeting",
      description: "",
      kind: { type: "choice", options: ["Hi", "Hello"] },
      default: "Hi",
    },
    {
      key: "repeat",
      pluginId: "hello",
      title: "Repeat",
      description: "How many times",
      kind: { type: "number", min: 1, max: 3 },
      default: 1,
    },
    {
      key: "signature",
      pluginId: "hello",
      title: "Signature",
      description: "",
      kind: { type: "text" },
      default: "",
    },
  ],
  pluginCommands: [
    {
      id: "hello.run",
      pluginId: "hello",
      title: "Say hello",
      keybinding: "mod+shift+h",
    },
  ],
  pluginValues: { "hello.loud": true, "hello.greeting": "Hello", "hello.repeat": 2 },
  pluginErrors: ["second/plugin.json: no id"],
};

function Probe() {
  const written = signal<string[]>([]);
  const ran = signal<string[]>([]);
  return (
    <View style={{ flex: 1 }}>
      <Text testID="written">{`written:${written().join(",")}`}</Text>
      <Text testID="ran">{`ran:${ran().join(",")}`}</Text>
      <SettingsPage
        colors={AYU_DARK}
        section="Plugins"
        state={STATE}
        onSelectSection={() => {}}
        onSetTheme={() => {}}
        onStepAgentSize={() => {}}
        onStepCodeSize={() => {}}
        onOpenSettingsFile={() => {}}
        update={{ state: "idle" }}
        updatable
        onCheckForUpdates={() => {}}
        onRestartToUpdate={() => {}}
        onExtensionAction={() => {}}
        onPluginValue={(key, value) => written.update((list) => [...list, `${key}=${JSON.stringify(value)}`])}
        onRunPluginCommand={(id) => ran.update((list) => [...list, id])}
        onOpenPluginsFolder={() => {}}
        onClose={() => {}}
      />
    </View>
  );
}

mount(Probe);
