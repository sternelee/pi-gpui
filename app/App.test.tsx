// `nsh test` opens the app headless and reads what it drew: the same assertions
// a screenshot would make, without a window.
import { expect, open, test } from "nsh/test";

// The message field, by the id the composer gives it: its placeholder and its
// text both change as it is used, so neither names it for long.
const FIELD = "id:composer-input";

/** Opens the settings page, which the app draws beside the docks. */
const settings = (app: { keyboard: { press: (keys: string) => Promise<void> } }) =>
  app.keyboard.press("mod+,");

/** Opens the app as a window: the phone-sized default is too narrow for the
 * dock and the page to sit beside each other. */
const openApp = () => open("./App.tsx", { width: 1280, height: 860 });

/** Opens the first session the sidebar lists. It reads octet's sessions when
 * the app starts, so the row is pressable only once that read has landed. */
const openSession = async (app: Awaited<ReturnType<typeof openApp>>) => {
  await app.press("hi");
  await app.waitFor(FIELD);
};

test("opens on the chat page", async () => {
  const app = await openApp();
  // No session is open, so the placeholder says how to start one.
  expect(app.texts()).toContain("Pick a session on the left or start a new one");
  expect(app.texts()).not.toContain("Appearance");
});

test("draws the settings page", async () => {
  const app = await openApp();
  await settings(app);
  for (const section of ["Appearance", "Fonts", "Plugins", "Extensions", "About"]) {
    expect(app.texts()).toContain(section);
  }
  expect(app.texts()).toContain("Theme");
  expect(app.texts()).toContain("System");
  expect(app.texts()).toContain("Ayu Dark");
});

test("switches to another section", async () => {
  const app = await openApp();
  await settings(app);
  await app.press("Fonts");
  expect(app.texts()).toContain("Interface font");
  expect(app.texts()).toContain(".SystemUIFont");
  expect(app.texts()).toContain("Code size");
});

test("the about section names the build", async () => {
  const app = await openApp();
  await settings(app);
  await app.press("About");
  expect(app.texts()).toContain("0.2.17");
  expect(app.texts()).toContain("0.10.7");
  expect(app.texts()).toContain("Open settings.json");
  expect(app.texts()).toContain("Check for updates");
  expect(app.texts()).toContain("No update is waiting.");
});

// The test runs as a development build, which has no installed app to replace,
// so a check answers at once instead of asking the repository: the same answer
// a person running the app from the source tree sees.
test("a check says a development build cannot update itself", async () => {
  const app = await openApp();
  await settings(app);
  await app.press("About");
  await app.press("Check");
  expect(app.texts()).toContain(
    "updates work in the installed app, not in a development build",
  );
});

test("the sidebar lists octet's projects", async () => {
  const app = await openApp();
  expect(app.texts()).toContain("Sessions");
});

test("every section draws its rows", async () => {
  const app = await openApp();
  await settings(app);
  await app.press("Plugins");
  expect(app.texts()).toContain("FOLDER");
  expect(app.texts()).toContain("Plugins folder");
  await app.press("Extensions");
  expect(app.texts()).toContain("INSTALLED");
  expect(app.texts()).toContain("AVAILABLE");
});

test("markdown draws every block kind", async () => {
  const app = await open("./src/views/Markdown.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("Title");
  expect(texts).toContain("Body text.");
  expect(texts).toContain("First");
  expect(texts).toContain("Second");
  expect(texts).toContain("let x = 1;");
  expect(texts).toContain("Quoted.");
});

test("a code block is highlighted", async () => {
  const app = await open("./src/views/Highlight.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("let");
  expect(texts).toContain("const");
  expect(texts).toContain("1");
});

test("a diff is highlighted line by line", async () => {
  const app = await open("./src/views/DiffHighlight.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("hunk:0");
  expect(texts).toContain("fn");
  expect(texts).toContain("main");
  expect(texts).toContain("two");
});

test("the file tree carries git's marks and line counts", async () => {
  const app = await open("./src/views/FileTree.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("entries:5");
  expect(texts).toContain("app");
  expect(texts).toContain("crates");
  expect(texts).toContain("main.rs");
  expect(texts).toContain("notes.md");
  expect(texts).toContain("target");
  // Two changed folders draw as modified; the one changed file adds a third.
  expect(texts.filter((text) => text === "M").length).toBe(3);
  expect(texts).toContain("U");
  expect(texts).toContain("+3");
  expect(texts).toContain("-1");
  expect(texts).toContain("+2");
});

test("the session tree draws its branches", async () => {
  const app = await open("./src/views/SessionTree.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("lines:5");
  expect(texts).toContain("current:1");
  expect(texts).toContain("forks:1");
  expect(texts.some((text) => text.startsWith("assistant|tee|"))).toBe(true);
  expect(texts.some((text) => text.startsWith("assistant|corner|a|"))).toBe(true);
  expect(texts).toContain("user||a|What is a monad?");
});

test("a plugin is found, read, and answers a command", async () => {
  const app = await open("./src/views/Plugins.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("errors:0");
  expect(texts).toContain("hello.greet|Say hello|composer");
  expect(texts).toContain("hello.greeting|Greeting|text");
  expect(texts).toContain("hello.loud|Loud|toggle");
  expect(texts).toContain("run:ok");
  expect(texts).toContain("reply:said hello");
});

test("a plugin asks, and the answer goes back", async () => {
  const app = await open("./src/views/Prompt.probe.tsx");
  const texts = app.texts();
  expect(texts).toContain("secret:API key|masked|Save");
  expect(texts).toContain("secretAnswer:ok");
  expect(texts).toContain("secretReply:secret received");
  expect(texts).toContain("form:2");
  expect(texts).toContain("env|Which environment?|Staging,Production");
  expect(texts).toContain("note|Anything to add?|");
  expect(texts).toContain("formAnswer:ok");
  expect(texts).toContain("formReply:form received");
});

test("the model and thinking chips are live", async () => {
  const app = await open("./src/views/Chips.probe.tsx");
  // The chip names the current model and its level.
  expect(app.texts()).toContain("Alpha 1");
  expect(app.texts()).toContain("Off");
  // The thinking chip opens the levels the model accepts.
  await app.press("Off");
  expect(app.texts()).toContain("High");
  await app.press("High");
  expect(app.texts()).toContain("picked:thinking:high");
  // The model chip opens the catalog, and the pick reaches the caller.
  await app.press("Alpha 1");
  expect(app.texts()).toContain("Beta 2");
  await app.press("Beta 2");
  expect(app.texts()).toContain("picked:model:beta-2");
});

test("a slash opens the command menu", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/");
  // Every command, in the order the menu lists them.
  expect(app.texts()).toContain("rows:compact,tree,model,new,session");
  // The first one is lit until a key moves the light.
  expect(app.texts()).toContain("lit:compact");
});

test("a slash narrows to the names it matches", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/mod");
  expect(app.texts()).toContain("rows:model");
  expect(app.texts()).toContain("lit:model");
});

test("the arrows move the light, and Enter runs it", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  expect(app.texts()).toContain("lit:model");
  await app.submit(FIELD);
  expect(app.texts()).toContain("sent:slash:model");
  // Running a command clears the field.
  expect(app.texts()).toContain("text:");
});

test("the light wraps around the list", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/");
  await app.keyboard.press("up");
  expect(app.texts()).toContain("lit:session");
});

test("Tab completes a command that takes arguments", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/comp");
  await app.keyboard.press("tab");
  expect(app.texts()).toContain("text:/compact ");
  // With the arguments to come, the menu is done.
  expect(app.texts()).toContain("rows:");
});

test("Escape closes the menu and leaves the text", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "/");
  await app.keyboard.press("escape");
  expect(app.texts()).toContain("rows:");
  expect(app.texts()).toContain("text:/");
  // Dismissed means dismissed: Enter sends what is there.
  await app.submit(FIELD);
  expect(app.texts()).toContain("sent:message:/");
});

test("a message that is not a command is sent as one", async () => {
  const app = await open("./src/views/Slash.probe.tsx");
  await app.type(FIELD, "hello");
  expect(app.texts()).toContain("rows:");
  await app.submit(FIELD);
  expect(app.texts()).toContain("sent:message:hello");
});

test("a session opens with the message field, and `/` offers commands", async () => {
  const app = await openApp();
  // The sidebar lists the project's sessions; the first one opens its chat.
  await openSession(app);
  await app.type(FIELD, "/");
  expect(app.texts()).toContain("/compact");
  expect(app.texts()).toContain("/tree");
  await app.keyboard.press("escape");
  expect(app.texts()).not.toContain("/compact");
});

test("a command picked with Enter runs in the app", async () => {
  const app = await openApp();
  await openSession(app);
  await app.type(FIELD, "/comp");
  await app.keyboard.press("enter");
  // No run has started yet, so compacting says what it needs first.
  expect(app.texts()).toContain("Start a session before compacting it.");
  // The notice stays until it is dismissed, as the hub's does.
  await app.press("Dismiss");
  expect(app.texts()).not.toContain("Start a session before compacting it.");
});

test("a tool call's session link is checked", async () => {
  const app = await open("./src/views/Links.probe.tsx");
  const texts = app.texts();
  // A real session of a listed project opens, with its own title.
  expect(texts).toContain("links:1");
  expect(texts).toContain("the subagent|session|hi");
  // A file that is not there says so.
  expect(texts).toContain("missing:unavailable|file not found");
});

test("moving in the tree asks for a session first", async () => {
  const app = await openApp();
  await openSession(app);
  await app.keyboard.press("mod+shift+t");
  expect(app.texts()).toContain("Session tree");
  // The tree opens on the current entry, and Enter there does nothing.
  await app.keyboard.press("up");
  await app.keyboard.press("enter");
  // Reading a session's tree does not start octet; a move needs one.
  expect(app.texts()).toContain("Start a session before moving in its tree.");
});

test("a pasted image rides with the message, not in its words", async () => {
  const app = await openApp();
  await openSession(app);
  // The bytes of a picture on the clipboard, as a screenshot puts them there.
  await app.paste(FIELD, { files: ["assets/icons/close.svg"] });
  // The field shows the attachment by name, and its words stay its own.
  await app.waitFor("id:drop-attachment-Image");
  expect(app.texts()).toContain("Image");
  expect(app.value(FIELD) ?? "").toBe("");
  // Dropping it takes it back out of the message.
  await app.press("drop-attachment-Image");
  expect(app.texts()).not.toContain("Image");
});

// A paste's files carry their own bytes, and its words are its own: the
// composer puts the first in the message and leaves the second to the field.
test("a paste carries its files to the field", async () => {
  const app = await open("./src/views/Paste.probe.tsx", { width: 900, height: 700 });
  await app.paste("id:paste-field", { files: ["assets/icons/close.svg"], text: "words" });
  await app.waitFor("id:heard");
  const heard = app.texts().join(" ");
  expect(heard).toContain('files:1 uris:0 text:"words"');
  expect(heard).toContain("bytes:close.svg:");
});

// A plugin's settings are drawn as the kind each one declares, and every
// control writes `<plugin>.<key>` as the settings file keeps it. The catalog is
// the probe's own, so the test does not depend on what is installed here.
test("a plugin's settings write under its name", async () => {
  const app = await open("./src/views/SettingsPlugins.probe.tsx", { width: 900, height: 700 });
  // The probe keeps what it was told on screen, one line per callback.
  const told = (prefix: string) => app.texts().find((line) => line.startsWith(prefix)) ?? "";

  // The plugin names itself, its command, its rows, and what could not load.
  expect(app.texts()).toContain("HELLO");
  expect(app.texts()).toContain("Say hello");
  expect(app.texts()).toContain("Command, mod+shift+h");
  expect(app.texts()).toContain("second/plugin.json: no id");
  expect(app.texts()).toContain("PLUGINS");
  // The values the settings file holds are what the controls show.
  expect(app.texts()).toContain("On");
  expect(told("ran:")).toBe("ran:");

  // A command runs, and each kind writes its own value: the toggle the one it
  // now holds, the choice its label, and the number one step from where it was.
  await app.press("Run");
  expect(told("ran:")).toBe("ran:hello.run");
  await app.press("Off");
  expect(told("written:")).toBe("written:hello.loud=false");
  await app.press("Hi");
  expect(told("written:")).toBe('written:hello.loud=false,hello.greeting="Hi"');
  await app.press("+");
  expect(told("written:")).toBe(
    'written:hello.loud=false,hello.greeting="Hi",hello.repeat=3',
  );

  // A text setting starts empty and writes what is typed into it.
  expect(app.value("id:plugin-hello-signature") ?? "").toBe("");
  await app.type("id:plugin-hello-signature", "Ada");
  expect(told("written:")).toContain('hello.signature="Ada"');
});
