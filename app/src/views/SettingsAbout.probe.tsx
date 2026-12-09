// A probe for the About section's update rows: the state it reports, the
// check the user can ask for, and the restart once an app is staged. A press
// on "cycle" moves the state on, so one probe shows every line.

import { mount, signal, Text, View } from "nsh";

import { AYU_DARK } from "../lib/theme";
import { SettingsPage, type UpdateState } from "./SettingsPage";

const STATES: UpdateState[] = [
  { state: "idle" },
  { state: "downloading", version: "9.9.9" },
  { state: "ready", version: "9.9.9" },
];

function Probe() {
  const step = signal(0);
  const checks = signal(0);
  const restarts = signal(0);
  return (
    <View style={{ flex: 1 }}>
      <Text testID="checks">{`checks:${checks()}`}</Text>
      <Text testID="restarts">{`restarts:${restarts()}`}</Text>
      <View style={{ height: 24, cursor: "pointer" }} onPress={() => step.update((n) => n + 1)}>
        <Text>cycle</Text>
      </View>
      <SettingsPage
        colors={AYU_DARK}
        section="About"
        state={{
          theme: "Ayu Dark",
          uiFont: ".SystemUIFont",
          agentSize: 13,
          codeFont: "JetBrains Mono",
          codeSize: 12,
          settingsPath: "/tmp/settings.json",
          dataDirectory: "/tmp/pi-gpui",
          appVersion: "0.2.17",
          octetVersion: "0.10.7",
          pluginCount: 0,
          installedExtensions: [],
          officialExtensions: [],
          pluginSettings: [],
          pluginCommands: [],
          pluginValues: {},
          pluginErrors: [],
        }}
        update={STATES[step() % STATES.length]}
        updatable
        onSelectSection={() => {}}
        onSetTheme={() => {}}
        onStepAgentSize={() => {}}
        onStepCodeSize={() => {}}
        onOpenSettingsFile={() => {}}
        onExtensionAction={() => {}}
        onPluginValue={() => {}}
        onRunPluginCommand={() => {}}
        onOpenPluginsFolder={() => {}}
        onCheckForUpdates={() => checks.update((n) => n + 1)}
        onRestartToUpdate={() => restarts.update((n) => n + 1)}
        onClose={() => {}}
      />
    </View>
  );
}

mount(Probe);
