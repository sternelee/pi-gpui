// A probe for what a paste carries: the event the field hears, in words.
import { mount, signal, Text, View } from "nsh";
import type { PasteEvent } from "nsh";

import { Input } from "nsh/base";

export function PasteProbe() {
  const heard = signal("nothing yet");
  return (
    <View style={{ flex: 1, padding: 20, gap: 10 }}>
      <Input
        testID="paste-field"
        value=""
        multiline
        onSubmit={() => {}}
        onChange={() => {}}
        onPaste={(event: PasteEvent) => {
          heard.set(
            `files:${event.files.length} uris:${event.uris.length} text:${JSON.stringify(event.text)} types:${event.files.map((file) => `${file.name}|${file.type}|${file.size}`).join(",")}`,
          );
          void (async () => {
            const sizes: string[] = [];
            for (const file of event.files) {
              try {
                const bytes = await file.arrayBuffer();
                sizes.push(`${file.name}:${bytes.byteLength}`);
              } catch (error) {
                sizes.push(`${file.name}:error ${String(error)}`);
              }
            }
            heard.set(
              `files:${event.files.length} uris:${event.uris.length} text:${JSON.stringify(event.text)} bytes:${sizes.join(",")}`,
            );
          })();
        }}
      />
      <Text testID="heard" style={{ fontSize: 13 }}>
        {heard()}
      </Text>
    </View>
  );
}

mount(PasteProbe);
