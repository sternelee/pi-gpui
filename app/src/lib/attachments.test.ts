import { expect, test } from "nsh/test";
import {
  attachmentsIn,
  base64Of,
  displayText,
  pathOfFileUrl,
  tokenOf,
  withAttachment,
} from "./attachments";

const IMAGE = "/var/folders/x/T/pi-clipboard-18f-2a-1.png";
const LINKED = "/var/folders/x/T/pi-gpui-attachments/18f-2a-2/notes.txt";

test("a message names its attachments in the order they were put in", () => {
  const text = `look at ${IMAGE} and ${LINKED}`;
  const attachments = attachmentsIn(text);
  expect(attachments.map((attachment) => attachment.label)).toEqual(["Image", "notes.txt"]);
  expect(attachments.map((attachment) => attachment.image)).toEqual([true, false]);
  expect(attachments[1].path).toBe(LINKED);
});

test("a message without attachments names none", () => {
  expect(attachmentsIn("just words")).toEqual([]);
  expect(attachmentsIn("/Users/me/pi-clipboard-notes.md")).toEqual([]);
});

test("the transcript shows the attachments by name", () => {
  expect(displayText(`look at ${IMAGE}`)).toBe("look at [Image]");
  expect(displayText(`read ${LINKED} then ${IMAGE}`)).toBe("read [notes.txt] then [Image]");
  expect(displayText("no attachments here")).toBe("no attachments here");
});

test("a file keeps the name it came with, the temp folder gone", () => {
  const [attachment] = attachmentsIn(`read ${LINKED}`);
  expect(tokenOf(attachment)).toBe("[notes.txt]");
});

test("adding one puts it after the words", () => {
  expect(withAttachment("", IMAGE)).toBe(IMAGE);
  expect(withAttachment("look", IMAGE)).toBe(`look ${IMAGE}`);
  expect(withAttachment(`look at ${LINKED} `, IMAGE)).toBe(`look at ${LINKED} ${IMAGE}`);
});

test("the base64 of bytes is what btoa writes", () => {
  expect(base64Of(new Uint8Array([104, 105]))).toBe("aGk=");
  const big = new Uint8Array(70000);
  big[0] = 1;
  expect(base64Of(big).length).toBe(Math.ceil(70000 / 3) * 4);
});

test("a file URL becomes the path it points at", () => {
  expect(pathOfFileUrl("file:///Users/me/My%20File.txt")).toBe("/Users/me/My File.txt");
  expect(pathOfFileUrl("/Users/me/plain.txt")).toBe("/Users/me/plain.txt");
});
