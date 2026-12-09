// Files and images that travel in a message, the way pi's terminal UI sends
// them: the message carries a path and the model reads the file with its own
// tools. A pasted image is a file in `$TMPDIR/pi-clipboard-<id>.<ext>`; any
// other file is a temporary symlink under `$TMPDIR/pi-gpui-attachments/<id>/`,
// so the message reads well while the original stays where it is. The paths are
// what `pi-gpui-native`'s `attachImage` and `attachFile` hand back, and these
// helpers read them back out of the text the field holds.

/** What a message carries besides its words. */
export interface Attachment {
  /** Shown in place of the path: `Image` for a picture, the file's name else. */
  label: string;
  /** What the message sends. */
  path: string;
  image: boolean;
}

/** A path in the temp folder this app made for a message. */
const CLIPBOARD = /(?:^|[\s"'(<])((?:\/[^\s"')]+)?\/pi-clipboard-[0-9a-fx-]+\.[A-Za-z0-9]+)/;
const LINKED = /(?:^|[\s"'(<])((?:\/[^\s"')]+)?\/pi-gpui-attachments\/[0-9a-fx-]+\/([^\s"')/]+))/;

/** Every attachment named in `text`, in the order they appear. */
export function attachmentsIn(text: string): Attachment[] {
  const found: { start: number; attachment: Attachment }[] = [];
  for (const match of text.matchAll(new RegExp(CLIPBOARD.source, "g"))) {
    found.push({
      start: match.index ?? 0,
      attachment: { label: "Image", path: match[1], image: true },
    });
  }
  for (const match of text.matchAll(new RegExp(LINKED.source, "g"))) {
    found.push({
      start: match.index ?? 0,
      attachment: { label: match[2], path: match[1], image: false },
    });
  }
  found.sort((left, right) => left.start - right.start);
  return found.map((entry) => entry.attachment);
}

/** How an attachment reads in a message: `[Image]`, `[notes.txt]`. */
export function tokenOf(attachment: Attachment): string {
  return `[${attachment.label}]`;
}

/** The text as the transcript shows it: the attachments by name, the words
 * kept. The message itself keeps the real paths. */
export function displayText(text: string): string {
  let out = text;
  for (const attachment of attachmentsIn(text)) {
    out = out.split(attachment.path).join(tokenOf(attachment));
  }
  return out;
}

/** The text with one attachment added at its end, where the words stop. */
export function withAttachment(text: string, path: string): string {
  const head = text.trimEnd();
  return head.length === 0 ? path : `${head} ${path}`;
}

/** A path's own name: what a message calls it. */
export function nameOf(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  return name.length === 0 ? path : name;
}

/** The extensions a picture travels as. */
const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff", "bmp"]);

/** Whether a path names a picture, by its extension. */
export function isImagePath(path: string): boolean {
  const dot = path.lastIndexOf(".");
  if (dot < 0) return false;
  return IMAGE_EXTENSIONS.has(path.slice(dot + 1).toLowerCase());
}

/** The bytes of a pasted file as the base64 `btoa` writes. */
export function base64Of(bytes: Uint8Array): string {
  const CHUNK = 0x8000;
  let binary = "";
  for (let index = 0; index < bytes.length; index += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(index, index + CHUNK));
  }
  return btoa(binary);
}

/** The path of a `file:` URL, as a file manager copies one. */
export function pathOfFileUrl(url: string): string {
  const rest = url.startsWith("file://") ? url.slice("file://".length) : url;
  try {
    return decodeURIComponent(rest);
  } catch {
    return rest;
  }
}
