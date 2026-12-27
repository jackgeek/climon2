// Where the selected session comes from, and which relays' links are down
// (resolutions #1135 and #1139, items 26 and 27; chrome.md, "The links
// slot"; WLINK-01 and WLINK-02 of the web monitor acceptance documents). The
// header of the wide layout has the links slot: one mark for this machine and
// one for each relay, of which the one of the selected session's machine is
// filled. The strip of the phone layout has one mark, with a count, and only
// while something is wrong.
//
// A machine is told from another by its relay's key, which a session's
// reference begins with, and never by a name: a relay may be called anything,
// `local` too. Whether a link is down is the web monitor's to say.
import type { Relay as Told } from "./messages";

/** What the links slot needs of a relay. */
export type Relay = Pick<Told, "relay" | "name" | "down">;

/** The mark of one machine. */
export type Mark = {
  /** The name of its relay, as the web monitor remembers it. Null for this machine, whatever a relay is called. */
  name: string | null;
  /** Whether the selected session comes from it. */
  source: boolean;
  /** Whether its link is down. */
  down: boolean;
};

/** The links slot. */
export type Slot = {
  /** This machine's mark, then each relay's, in the web monitor's order. */
  marks: Mark[];
  /** Whether changes to the relays are not followed. */
  notice: boolean;
  /** The same in words, for who cannot see the marks. */
  says: string;
};

/** The key of the relay that the session `session` comes from, empty for one of this machine. */
export function origin(session: string): string {
  return session.slice(0, Math.max(0, session.indexOf("/")));
}

/** What `mark`, which is filled, says in words. */
function from({ name }: Mark): string {
  return name === null ? "Selected session comes from this machine." : `Selected session comes from the relay ${name}.`;
}

/** What `marks` and `notice` say in words. */
function worded(marks: Mark[], notice: boolean): string {
  const source = marks.find(({ source }) => source);
  const down = marks.filter(({ down }) => down).map(({ name }) => name);
  return [
    source ? from(source) : "No session selected.",
    ...(down.length > 0 ? [`Link down: ${down.join(", ")}.`] : []),
    ...(notice ? ["Relay changes not followed."] : []),
  ].join(" ");
}

/**
 * The links slot while the relays are `relays`, the session `selected` is
 * selected, if any, and changes are not followed if `notice`. There is none
 * while no relay is remembered.
 */
export function slot(relays: Relay[], selected: string | null, notice: boolean): Slot | null {
  if (relays.length === 0) {
    return null;
  }
  const key = selected === null ? null : origin(selected);
  const marks = [
    { name: null, source: key === "", down: false },
    ...relays.map(({ relay, name, down }) => ({ name, source: key === relay, down })),
  ];
  return { marks, notice, says: worded(marks, notice) };
}

/** What says that `down` links are down. Nothing when none is. */
const broken = (down: number): string[] =>
  down === 0 ? [] : [`${down} relay ${down === 1 ? "link" : "links"} down`];

/**
 * The one mark of the phone's strip, and what it says in words: how many of
 * `relays` have their link down. There is none while every link is up and
 * changes are followed.
 */
export function trouble(relays: Relay[], notice: boolean): { text: string; says: string } | null {
  const down = relays.filter((relay) => relay.down).length;
  const says = [...broken(down), ...(notice ? ["Relay changes not followed"] : [])];
  return says.length === 0 ? null : { text: `○ ${down}`, says: says.join(". ") };
}
