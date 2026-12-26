// Where the page shows text that it did not write: what a session, a relay,
// a machine or another browser calls itself or says, and what a daemon, a
// relay or the web monitor says in its own words (WTERM-03 of the web
// monitor acceptance documents; THR-07 of the threat model). Such text is
// shown as its characters. It is never markup, a link or a style, and it
// keeps its writing direction to itself, so that it cannot change the order
// of the text beside it.
//
// Every such place has a name in `PLACES`, and its text is written by one of
// the functions here and by nothing else. The page's unit tests read the
// page's source and hold it to that (tests/supplied.test.ts), and the Page test
// of WTERM-03 shows hostile text in each place of the list.

/** Every place where the page shows text that it did not write. */
export const PLACES = [
  "sessions-row",
  "sessions-row-said",
  "status-item",
  "status-machine",
  "links-slot",
  "links-slot-said",
  "toast",
  "toast-heard",
  "announced",
  "said",
  "in-place",
  "annotations",
  "annotations-field",
  "annotated",
  "delete",
  "links-row",
  "links-detail",
  "links-said",
  "links-field",
  "forget",
  "browser-card",
  "browser-own",
  "browser-field",
  "passkey",
  "passkey-said",
  "pair",
  "pair-field",
  "pair-said",
  "palette",
  "reader-row",
  "copy-cell",
  "copy-text",
  "picture",
  "settings",
  "pairing-page",
] as const;

/** One of those places. */
export type Place = (typeof PLACES)[number];

/** An attribute whose text is said or shown by the browser, and never drawn in the page. */
export type Said = "aria-label" | "title";

/** What of an element is written here. */
type Sink = Pick<Element, "setAttribute">;

/** The characters that change the direction text is drawn in: the marks, embeddings, overrides and isolates of the Unicode bidirectional algorithm. */
const DIRECTS = /[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/**
 * `text` without the characters that change the direction of writing: for
 * a text that stands inside a sentence of the page's own, where no element
 * keeps it apart.
 */
export function undirected(text: string): string {
  return text.replace(DIRECTS, "");
}

/**
 * Says that `element` is the place `place`, whose text the caller writes
 * itself: text nodes, and elements that hold nothing else. It is for what is
 * drawn cell by cell, as a session's own rows are.
 */
export function sink<Part extends Sink>(element: Part, place: Place): Part {
  element.setAttribute("data-plain", place);
  return element;
}

/** The place `place` in `element`, with a writing direction of its own. */
function apart<Part extends Sink>(element: Part, place: Place): Part {
  sink(element, place).setAttribute("dir", "auto");
  return element;
}

/** Shows `text` in `element`, the place `place`, as its characters. */
export function plain(element: Sink & { textContent: string | null }, place: Place, text: string | null | undefined): void {
  apart(element, place).textContent = text ?? "";
}

/** Has the field `element`, the place `place`, hold `text` for the user to change. */
export function filled(element: Sink & { value: string }, place: Place, text: string | null | undefined): void {
  apart(element, place).value = text ?? "";
}

/**
 * Has `element` say `text` in each of `attributes`, as the place `place`. A
 * browser shows a title in a box of its own, and a screen reader says a
 * label: neither is drawn among the page's text.
 */
export function labelled(element: Sink, place: Place, text: string, ...attributes: Said[]): void {
  element.setAttribute("data-plain-said", place);
  for (const attribute of attributes) {
    element.setAttribute(attribute, text);
  }
}
