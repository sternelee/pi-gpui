// A plugin asks, the app answers: the prompt appears, the answer goes back,
// and the plugin confirms it got it.
import { effect, mount, signal, Text, View } from "nsh";
import { Plugins } from "pi-gpui-native";

const plugins = new Plugins();

/** Waits until `check` returns something, or gives up. */
function waitFor<T>(check: () => T | undefined): Promise<T | undefined> {
  return new Promise((resolve) => {
    let attempts = 0;
    const tick = () => {
      const value = check();
      if (value !== undefined || attempts > 60) {
        resolve(value);
        return;
      }
      attempts += 1;
      setTimeout(tick, 50);
    };
    tick();
  });
}

const report = signal<string[]>([]);
const add = (line: string) => report.set([...report(), line]);

function Probe() {
  effect(() => {
    const run = async () => {
      // A masked field: the prompt appears with its title and the secret flag.
      plugins.runCommand("asker.secret", "", "");
      const secret = await waitFor(() => {
        plugins.drain();
        const open = JSON.parse(plugins.prompts()) as {
          id: string;
          title: string;
          secret: boolean;
          submitLabel: string;
        }[];
        return open.find((prompt) => prompt.id === "s1");
      });
      add(
        `secret:${secret?.title ?? "none"}|${secret?.secret ? "masked" : "plain"}|${secret?.submitLabel ?? "-"}`,
      );

      // Answering it goes back to the plugin, which confirms.
      const answerError = secret
        ? plugins.answerPrompt("asker", "s1", "sk-test-123")
        : "no prompt";
      add(`secretAnswer:${answerError === "" ? "ok" : answerError}`);
      const secretReply = await waitFor(() => {
        const events = JSON.parse(plugins.drain()) as { kind: string; message?: any }[];
        return events.find(
          (event) => event.kind === "record" && event.message?.params?.text === "secret received",
        )
          ? "secret received"
          : undefined;
      });
      add(`secretReply:${secretReply ?? "none"}`);

      // A form: two questions, one with options and one that takes text.
      plugins.runCommand("asker.form", "", "");
      const form = await waitFor(() => {
        plugins.drain();
        const open = JSON.parse(plugins.prompts()) as {
          id: string;
          form?: { questions: { id: string; title: string; options: { label: string }[] }[] };
        }[];
        return open.find((prompt) => prompt.id === "f1");
      });
      add(`form:${form ? form.form?.questions.length : 0}`);
      for (const question of form?.form?.questions ?? []) {
        add(`${question.id}|${question.title}|${question.options.map((o) => o.label).join(",")}`);
      }

      const formError = form
        ? plugins.answerForm(
            "asker",
            "f1",
            JSON.stringify([
              { selected: [1], text: "" },
              { selected: [], text: "ship it" },
            ]),
          )
        : "no form";
      add(`formAnswer:${formError === "" ? "ok" : formError}`);
      const formReply = await waitFor(() => {
        const events = JSON.parse(plugins.drain()) as { kind: string; message?: any }[];
        return events.find(
          (event) => event.kind === "record" && event.message?.params?.text === "form received",
        )
          ? "form received"
          : undefined;
      });
      add(`formReply:${formReply ?? "none"}`);
    };
    run();
  });
  return (
    <View style={{ flex: 1 }}>
      {report().map((line) => (
        <Text>{line}</Text>
      ))}
    </View>
  );
}

mount(Probe);
