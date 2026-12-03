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
  // The highlighter split the block into colored runs, not one plain string.
  expect(texts).toContain("let");
  expect(texts).toContain("const");
  expect(texts).toContain("1");
});

test("a diff is highlighted line by line", async () => {
  const app = await open("./src/views/DiffHighlight.probe.tsx");
  const texts = app.texts();
  // The hunk header stays plain; the code lines split into colored runs.
  expect(texts).toContain("hunk:0");
  expect(texts).toContain("fn");
  expect(texts).toContain("main");
  expect(texts).toContain("two");
});
