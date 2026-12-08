// `nsh test` opens the app headless and reads what it drew: the same assertions
// a screenshot would make, without a window.
import { expect, open, test } from "nsh/test";

test("draws the settings page", async () => {
  const app = await open("./App.tsx");
  for (const section of ["Appearance", "Fonts", "Plugins", "Extensions", "About"]) {
    expect(app.texts()).toContain(section);
  }
  expect(app.texts()).toContain("Theme");
  expect(app.texts()).toContain("System");
  expect(app.texts()).toContain("Ayu Dark");
});

test("switches to another section", async () => {
  const app = await open("./App.tsx");
  await app.press("Fonts");
  expect(app.texts()).toContain("Interface font");
  expect(app.texts()).toContain(".SystemUIFont");
  expect(app.texts()).toContain("Code size");
});

test("the about section names the build", async () => {
  const app = await open("./App.tsx");
  await app.press("About");
  expect(app.texts()).toContain("0.2.17");
  expect(app.texts()).toContain("0.10.7");
  expect(app.texts()).toContain("Open settings.json");
});

test("the sidebar lists octet's projects", async () => {
  const app = await open("./App.tsx");
  expect(app.texts()).toContain("Sessions");
});

test("every section draws its rows", async () => {
  const app = await open("./App.tsx");
  await app.press("Plugins");
  expect(app.texts()).toContain("PLUGIN SETTINGS");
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

test("a tool call's session link is checked", async () => {
  const app = await open("./src/views/Links.probe.tsx");
  const texts = app.texts();
  // A real session of a listed project opens, with its own title.
  expect(texts).toContain("links:1");
  expect(texts).toContain("the subagent|session|hi");
  // A file that is not there says so.
  expect(texts).toContain("missing:unavailable|file not found");
});
