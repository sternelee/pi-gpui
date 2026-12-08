// Slash commands in the message field, as `src/chat/slash.rs` has them: a
// `/name` with no whitespace opens the menu, prefixes rank first, and Enter
// runs a command whose arguments are optional.
//
// The list is what the nsh app can actually do today. `fork`, `clone`, `name`,
// `copy` and `export` need backend calls the native module does not have yet
// (fork, rename, clipboard, HTML export), so they are not offered until they
// work rather than showing a row that says so.

/** One row of the menu. */
export interface SlashCommand {
  /** Without the leading slash. */
  name: string;
  description: string;
  /** Shown as a hint after the name, e.g. `[instructions]`. */
  arguments?: string;
  /** The keyboard shortcut for the same action, as `keymap` names it. */
  keys?: string;
}

export const COMMANDS: SlashCommand[] = [
  {
    name: "compact",
    description: "Summarize earlier history to free up context",
    arguments: "[instructions]",
  },
  { name: "tree", description: "Browse the session tree and move to another point", keys: "mod+shift+t" },
  { name: "model", description: "Switch the model", keys: "mod+shift+m" },
  { name: "new", description: "Start a new session", keys: "mod+n" },
  { name: "session", description: "Show session info, usage and cost" },
];

/** The names the app answers to, for telling a command from a message. */
export const COMMAND_NAMES: Set<string> = new Set(COMMANDS.map((command) => command.name));

/** The command name being typed: the text is `/` plus a name without spaces. */
export function typedQuery(text: string): string | undefined {
  if (!text.startsWith("/")) return undefined;
  const query = text.slice(1);
  return /\s/.test(query) ? undefined : query;
}

/**
 * The commands matching `query`, in menu order: name prefixes first, then
 * names containing it, then descriptions containing it.
 */
export function matching(query: string, commands: SlashCommand[] = COMMANDS): SlashCommand[] {
  const needle = query.toLowerCase();
  const ranked: { rank: number; index: number; command: SlashCommand }[] = [];
  commands.forEach((command, index) => {
    const name = command.name.toLowerCase();
    let rank: number;
    if (name.startsWith(needle)) rank = 0;
    else if (name.includes(needle)) rank = 1;
    else if (command.description.toLowerCase().includes(needle)) rank = 2;
    else return;
    ranked.push({ rank, index, command });
  });
  ranked.sort((left, right) => left.rank - right.rank || left.index - right.index);
  return ranked.map((entry) => entry.command);
}

/** Splits `/name rest` into the name and its trimmed arguments. */
export function parse(text: string): { name: string; arguments: string } | undefined {
  const rest = text.trim();
  if (!rest.startsWith("/")) return undefined;
  const body = rest.slice(1);
  if (body.length === 0) return undefined;
  const split = body.search(/\s/);
  const name = split < 0 ? body : body.slice(0, split);
  const args = split < 0 ? "" : body.slice(split).trim();
  return name.length > 0 ? { name, arguments: args } : undefined;
}

/**
 * Whether Enter on this row runs it right away: a command whose arguments are
 * optional has nothing left to type; one that takes them completes the name
 * so they can follow (as `accept_slash` does).
 */
export function runsOnEnter(command: SlashCommand): boolean {
  return command.arguments === undefined || command.arguments.startsWith("[");
}

/** The text a command needs to run, once its name is complete. */
export function completion(command: SlashCommand): string {
  return `/${command.name} `;
}
