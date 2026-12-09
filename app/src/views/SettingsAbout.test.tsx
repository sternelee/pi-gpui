// The About section's update rows: what the state says, and the two things the
// user can do about it.
import { expect, open, test } from "nsh/test";

const probe = () => open("./SettingsAbout.probe.tsx", { width: 1000, height: 700 });

test("says when no update is waiting, and offers a check", async () => {
  const app = await probe();
  expect(app.texts()).toContain("Check for updates");
  expect(app.texts()).toContain("No update is waiting.");
  expect(app.texts()).toContain("Check");
});

test("reports the download as it happens", async () => {
  const app = await probe();
  await app.press("cycle");
  expect(app.texts()).toContain("Downloading 9.9.9…");
  expect(app.texts()).toContain("Checking…");
});

test("offers the restart once the app is staged", async () => {
  const app = await probe();
  await app.press("cycle");
  await app.press("cycle");
  expect(app.texts()).toContain("Pi GPUI 9.9.9 is downloaded; restart to use it.");
  await app.press("Restart");
  expect(app.texts()).toContain("restarts:1");
});

test("a check is what the button asks for", async () => {
  const app = await probe();
  await app.press("Check");
  expect(app.texts()).toContain("checks:1");
});
