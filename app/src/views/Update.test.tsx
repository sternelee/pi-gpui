// The title bar's update chip, as the updater's two states draw it.
import { expect, open, test } from "nsh/test";

const probe = () => open("./Update.probe.tsx", { width: 900, height: 400 });

test("draws the download while it happens", async () => {
  const app = await probe();
  expect(app.texts()).toContain("Downloading 9.9.9");
});

test("offers a restart once the app is staged", async () => {
  const app = await probe();
  expect(app.texts()).toContain("Restart to update");
  expect(app.texts()).toContain("restarts:0");
});

test("a press asks for the restart", async () => {
  const app = await probe();
  await app.press("Restart to update");
  expect(app.texts()).toContain("restarts:1");
});
