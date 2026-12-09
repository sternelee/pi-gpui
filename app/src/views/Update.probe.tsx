// A probe for the updater's two appearances in the title bar: the download as
// it happens, and the restart once the app is staged. It mounts the real title
// bar with an update forced on, so a press of the chip can be counted.

import { mount, signal, Text, View } from "nsh";

import { AYU_DARK } from "../lib/theme";
import { TitleBar } from "./TitleBar";

function Probe() {
  const restarts = signal(0);
  return (
    <View style={{ flex: 1, flexDirection: "column" }}>
      <Text testID="restarts">{`restarts:${restarts()}`}</Text>
      <TitleBar
        colors={AYU_DARK}
        active
        status="ready"
        leftDockShown
        rightDockShown={false}
        detailsExpanded={false}
        hasSessions
        update={{ state: "downloading", version: "9.9.9" }}
        onRestartToUpdate={() => restarts.update((count) => count + 1)}
        onToggleLeftDock={() => {}}
        onToggleRightDock={() => {}}
        onToggleDetails={() => {}}
        onOpenSettings={() => {}}
        onReloadSessions={() => {}}
      />
      <TitleBar
        colors={AYU_DARK}
        active={false}
        status="ready"
        leftDockShown
        rightDockShown={false}
        detailsExpanded={false}
        hasSessions
        update={{ state: "ready", version: "9.9.9" }}
        onRestartToUpdate={() => restarts.update((count) => count + 1)}
        onToggleLeftDock={() => {}}
        onToggleRightDock={() => {}}
        onToggleDetails={() => {}}
        onOpenSettings={() => {}}
        onReloadSessions={() => {}}
      />
    </View>
  );
}

mount(Probe);
