// Which status items a row has room for, and how wide each is (resolution
// #1137, "What replaces the status drawer and bar"; WUI-07 of the web monitor
// acceptance documents). The row is the header of the wide layout or the
// strip of the phone layout. The label is cut first, then items go from the
// end of the list.

/** The seven status items, by their names in `config.toml`. */
export type Kind = "label" | "status" | "control" | "key_mode" | "error" | "links" | "palette_hint";

/** An entry of a list of items. */
export type Entry = {
  item: Kind;
  /** In CSS pixels, or as a percentage of the row such as `40%`. Its text's own width if none is set. */
  width?: number | string;
  /** Whether it is cut to what the others leave, and not dropped while some of that is left. */
  rest?: true;
};

/** What the header shows while `web.header.items` is unset. */
export const HEADER: Entry[] = [
  { item: "label" },
  { item: "status" },
  { item: "control" },
  { item: "key_mode" },
  { item: "error", rest: true },
  { item: "links" },
];

/** What the strip shows while `web.strip.items` is unset. */
export const STRIP: Entry[] = [
  { item: "label" },
  { item: "status" },
  { item: "control" },
  { item: "links" },
];

/** How narrow an item is cut before another is dropped, in CSS pixels: some eight letters. */
export const LEAST = 64;

/** The items that are not there at all while they have nothing to show, whatever width is set. */
const ABSENT: Kind[] = ["links", "palette_hint"];

/** Whether `entry` takes room while its text is `text`. One with a width of its own keeps it when it is blank. */
export function takes({ item, width }: Entry, text: string): boolean {
  return text !== "" || (width !== undefined && !ABSENT.includes(item));
}

/** The pixels that `width` sets on a row `room` wide. */
function set(width: number | string, room: number): number {
  return typeof width === "number"
    ? width
    : Math.max(1, Math.floor((Number.parseInt(width) * room) / 100));
}

/** The room an item needs: `full` to show all of it, and `least` when it is cut as far as it goes. */
export type Need = { item: Kind; least: number; full: number };

/** What `entry` needs on a row `room` wide, where its text is `natural` wide. */
export function need({ item, width, rest }: Entry, natural: number, room: number): Need {
  if (width !== undefined) {
    const full = set(width, room);
    return { item, least: full, full };
  }
  const cut = item === "label" || rest;
  return { item, least: cut ? Math.min(natural, LEAST) : natural, full: natural };
}

/** The least room of `needs`, `gap` apart. */
function least(needs: Need[], gap: number): number {
  return needs.reduce((sum, need) => sum + gap + need.least, -gap);
}

/**
 * The widths of the items that stay on a row `room` wide, `gap` apart, for
 * what each item of the list needs. They are the first of the list: the
 * others are dropped. The first stays even alone, cut to the row. The label
 * is as wide as the others leave it.
 */
export function fit(needs: Need[], room: number, gap: number): number[] {
  const kept = [...needs];
  while (kept.length > 1 && least(kept, gap) > room) {
    kept.pop();
  }
  let spare = room - least(kept, gap);
  const widths = kept.map((need) => Math.min(need.least, room));
  const grow = (label: boolean) => {
    for (const [at, need] of kept.entries()) {
      if ((need.item === "label") === label) {
        const more = Math.max(0, Math.min(spare, need.full - need.least));
        widths[at] += more;
        spare -= more;
      }
    }
  };
  grow(false);
  grow(true);
  return widths;
}
