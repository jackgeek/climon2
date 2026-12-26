// The order of the command palette, as the monitor library has it
// (crates/climon2-monitor/src/command/ranking.rs and src/search.rs): with a
// query, the commands whose names it finds, the closest first, and with none
// the commands that were run, the latest first, and then the rest. The
// library generates cases that this file is tested against.
//
// How close a name is, is the score of `SkimMatcherV2` of the crate
// `fuzzy-matcher`, with its default numbers: letters side by side and at the
// start of a word count most, and a gap costs more the longer it is. The name
// of a command has only letters and spaces, so the crate's rules for other
// characters are not here.

/** What each letter that is found counts. */
const FOUND = 16;
/** What the first letter of a word counts besides. The first letter of all counts twice. */
const HEAD = 8;
/** What a letter right after the one before it counts besides, at least. */
const BESIDE = 4;
/** What a gap costs, and each letter in it. */
const GAP = -3;
const PASSED = -1;

/** Where a query was found in a text: how close it is, and the places of the letters that it used. */
export type Matched = { score: number; letters: readonly number[] };

/** A query of which nothing is found yet. */
const START: Matched = { score: 0, letters: [] };
/** One that is not found. */
const NOWHERE: Matched = { ...START, score: -Infinity };

/** `way`, which counts `score` more. */
const and = ({ score, letters }: Matched, more: number): Matched => ({ score: score + more, letters });

/** The better of two ways, and the first of two that are as good. */
const better = (one: Matched, other: Matched) => (one.score >= other.score ? one : other);

/** What a letter after `before` counts for its place alone. */
function place(before: string | undefined): number {
  if (before === undefined) {
    return 2 * HEAD;
  }
  return before === " " ? HEAD : 0;
}

/**
 * Finds the characters of `query` in `text`, in order, whatever their case.
 * An empty query is found in every text, with no letters.
 */
export function matched(query: string, text: string): Matched | undefined {
  const letters = [...text.toLowerCase()];
  const places = letters.map((_, at) => place(letters[at - 1]));
  // The best ways to find the query so far, by how much of the text they
  // have read: those that end with its last letter, and those that passed it.
  let found = [NOWHERE, ...letters.map(() => NOWHERE)];
  let passed = found.map(() => START);
  let best = START;
  for (const wanted of query.toLowerCase()) {
    const [ends, goes] = [[NOWHERE], [NOWHERE]];
    for (const [at, letter] of letters.entries()) {
      const way = better(and(found[at], Math.max(places[at], BESIDE)), and(passed[at], places[at]));
      ends.push(letter === wanted ? { score: way.score + FOUND, letters: [...way.letters, at] } : NOWHERE);
      goes.push(better(and(ends[at], GAP + PASSED), and(goes[at], PASSED)));
    }
    [found, passed] = [ends, goes];
    // Of ways that are as good the last one is taken.
    best = found.reduceRight(better);
  }
  return best.score === -Infinity ? undefined : best;
}

/** A command of the palette, and the places in its name of the letters that the query used. */
export type Ranked<Command> = { command: Command; letters: readonly number[] };

/** The entries of the palette for `query` among `commands`, of which those of the IDs `recent` were run, the latest first. */
export function ranked<Command extends { id: string; name: string }>(
  query: string,
  commands: readonly Command[],
  recent: readonly string[],
): Ranked<Command>[] {
  const found = commands.flatMap((command) => {
    const found = matched(query, command.name);
    return found ? [{ command, ...found }] : [];
  });
  // One that was not run comes after all that were.
  const run = ({ id }: Command) => (query === "" && recent.includes(id) ? recent.indexOf(id) : recent.length);
  found.sort((one, other) => other.score - one.score || run(one.command) - run(other.command));
  return found.map(({ command, letters }) => ({ command, letters }));
}

/** The entries of `ranked`, as they were run in `recent`, with those of a group together. The groups are in the order of `commands`. */
export function grouped<Command extends { id: string; name: string; group: string }>(
  query: string,
  commands: readonly Command[],
  recent: readonly string[],
): Ranked<Command>[] {
  const groups = commands.map(({ group }) => group);
  const at = ({ command }: Ranked<Command>) => groups.indexOf(command.group);
  return ranked(query, commands, recent).sort((one, other) => at(one) - at(other));
}
