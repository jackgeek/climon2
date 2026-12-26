// Text that the page did not write, as a test gives it to a page: text that
// looks like markup, script, a style, an address, and that holds characters
// which change the direction of writing. And what the page made of it,
// read from the browser: where it stands, whether anything of it became an
// element, a link or a script that ran, whether it can change the order of
// text beside it, and how it ends where the layout cuts it.
import type { Page } from "@playwright/test";
import type { Place } from "../../climon2-web/page/src/supplied";

/** What every such text begins with. No word of the page holds it. */
export const MARK = "Zq7w";

/** What such a text holds after its name. Were it markup, it would set `ran`, hide the page, draw a picture and make a link. */
const BODY = [
  '<img src=x onerror="globalThis.ran=1">',
  "<script>globalThis.ran=1</script>",
  "<style>*{display:none}</style>",
  '<a href="https://elsewhere.example/">https://elsewhere.example/</a>',
  "javascript:globalThis.ran=1",
  "&lt;b&gt;",
  "\u202eesrever \u2067detalosi \u200fkram",
].join(" ");

/** Every such text that a test made, by which the page's are known again. */
const MADE = new Set<string>();

/** The hostile text of the field `of`: long enough for every layout to cut it. */
export function hostile(of: string): string {
  const text = `${MARK}:${of} ${BODY}`;
  MADE.add(text);
  return text;
}

/** One of 64 bytes at most, as a paired browser's name is. */
export function brief(of: string): string {
  const text = `${MARK}:${of} <img src=x onerror=ran=1> \u202e<b>`;
  MADE.add(text);
  return text;
}

/** What the page made of the hostile texts it was given. */
export type Held = {
  /** What is wrong, each fault in words. None is. */
  faults: string[];
  /** The places that show such a text now, where it can be seen. */
  seen: Place[];
  /** The places that hold one now, seen or not. */
  held: Place[];
};

/**
 * Reads `page`. `cells` are the places that the page draws cell by cell, as
 * a session's own rows are: their text is pieces of what was given, in
 * elements of the page's own. `heard` are those that only a screen reader
 * says.
 */
export function held(page: Page, cells: readonly Place[] = [], heard: readonly Place[] = []): Promise<Held> {
  return page.evaluate(
    ({ mark, made, cells, heard }) => {
      const DIRECTS = /[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;
      const faults: string[] = [];
      const seen = new Set<string>();
      const held = new Set<string>();
      const short = (text: string) => JSON.stringify(text.slice(0, 60));
      const named = (element: Element) => `<${element.tagName.toLowerCase()}${element.id ? `#${element.id}` : ""}${element.className && typeof element.className === "string" ? `.${element.className}` : ""}>`;
      const visible = (element: Element) => {
        const { width, height } = element.getBoundingClientRect();
        return width > 0 && height > 0 && getComputedStyle(element).visibility === "visible";
      };
      /** Whether `line` is one text that was given, or a session's name and its title with the dot between them. */
      const alone = (line: string) => line.split(" • ").every((part) => made.includes(part));
      /** A line that holds a given text is that text alone, or has no character that changes the direction of writing. */
      const apart = (text: string, where: string) => {
        for (const line of text.split("\n").filter((line) => line.includes(mark))) {
          if (!alone(line.trim()) && DIRECTS.test(line)) {
            faults.push(`${where}: a text that can change its direction stands beside other text: ${short(line)}`);
          }
          DIRECTS.lastIndex = 0;
        }
      };
      /** Every given text that `text` names is in it whole, character for character, but for those characters where it is in a sentence. */
      const whole = (text: string, where: string) => {
        for (const one of made.filter((one) => text.includes(one.slice(0, one.indexOf(" "))  + " "))) {
          if (!text.includes(one) && !text.includes(one.replace(DIRECTS, ""))) {
            faults.push(`${where}: not the characters that were given: ${short(text)}`);
          }
        }
      };
      /** Where the layout cuts what `sink` shows, it ends with an ellipsis. */
      const cut = (sink: Element, where: string) => {
        for (let at: Element | null = sink; at && at !== document.body; at = at.parentElement) {
          const style = getComputedStyle(at);
          const clips = (overflow: string) => overflow === "hidden" || overflow === "clip";
          if (clips(style.overflowX) && at.scrollWidth > at.clientWidth + 1) {
            if (style.textOverflow !== "ellipsis") {
              faults.push(`${where}: cut by ${named(at)} with no ellipsis`);
            }
            return;
          }
          if (clips(style.overflowY) && at.scrollHeight > at.clientHeight + 1 && at.contains(sink) && at === sink) {
            if (style.getPropertyValue("-webkit-line-clamp") === "none" || style.getPropertyValue("-webkit-line-clamp") === "") {
              faults.push(`${where}: its lines are cut by ${named(at)} with no ellipsis`);
            }
            return;
          }
        }
      };

      // What stands in the document as text: in each element, the text nodes of its own, taken together.
      const sinks = new Set<Element>();
      for (const holder of document.querySelectorAll("*")) {
        const own = [...holder.childNodes].filter((node) => node instanceof Text).map((node) => (node as Text).data).join("");
        // What a session draws in its own rows is xterm.js's.
        if (!own.includes(mark) || holder.closest("script, .xterm-rows, .xterm-helpers, .xterm-accessibility")) {
          continue;
        }
        const sink = holder.closest("[data-plain]");
        if (!sink) {
          faults.push(`a text in no place of the page's list, in ${named(holder)}: ${short(own)}`);
          continue;
        }
        const place = sink.getAttribute("data-plain") as string;
        const where = `${place} ${named(sink)}`;
        held.add(place);
        sinks.add(sink);
        if (!visible(holder)) {
          continue;
        }
        seen.add(place);
        if (cells.includes(place as never)) {
          // A piece of a given text, in an element that keeps what its original had.
          const all = holder.textContent ?? "";
          const piece = all.replace(/…$/, "").trim();
          if (!made.some((one) => one.includes(piece) || all.includes(one))) {
            faults.push(`${where}: not the characters that were given: ${short(own)}`);
          }
          if (place === "picture" && DIRECTS.test(own) && made.includes(own) && !/isolate|plaintext/.test(getComputedStyle(holder).unicodeBidi)) {
            faults.push(`${where}: a copy of a text does not keep its direction to itself: ${short(own)}`);
          }
          DIRECTS.lastIndex = 0;
        }
      }
      for (const sink of sinks) {
        const place = sink.getAttribute("data-plain") as string;
        const where = `${place} ${named(sink)}`;
        const text = sink.textContent ?? "";
        if (sink.querySelector("a, img, script, style, iframe, link, object, embed, form, base, [href], [src]:not(svg *), [onerror], [onclick]")) {
          faults.push(`${where}: a text became an element`);
        }
        if (cells.includes(place as never)) {
          continue;
        }
        if (sink.childElementCount > 0) {
          faults.push(`${where}: a place that holds an element`);
        }
        whole(text, where);
        if (!visible(sink) || heard.includes(place as never)) {
          continue;
        }
        const style = getComputedStyle(sink);
        apart(/pre/.test(style.whiteSpace) ? text : text.replaceAll("\n", " "), where);
        if (text.split("\n").some((line) => alone(line.trim()) && DIRECTS.test(line)) && !/isolate|plaintext/.test(style.unicodeBidi)) {
          faults.push(`${where}: it does not keep its direction to itself (${style.unicodeBidi})`);
        }
        DIRECTS.lastIndex = 0;
        cut(sink, where);
      }

      // What a browser shows or says of an element, and what a field holds.
      for (const element of document.querySelectorAll("*")) {
        for (const { name, value } of element.attributes) {
          if (!value.includes(mark) || name === "value") {
            continue;
          }
          const place = element.getAttribute("data-plain-said");
          const where = `${place} ${named(element)} ${name}`;
          if (!place || !["title", "aria-label"].includes(name)) {
            faults.push(`a text in the attribute ${name} of ${named(element)}, which is no place of the page's list: ${short(value)}`);
            continue;
          }
          held.add(place);
          seen.add(place);
          whole(value, where);
          if (name === "title") {
            apart(value, where);
          }
        }
        if ((element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) && element.value.includes(mark)) {
          const place = element.getAttribute("data-plain");
          if (!place) {
            faults.push(`a text in the field ${named(element)}, which is no place of the page's list: ${short(element.value)}`);
            continue;
          }
          held.add(place);
          if (visible(element)) {
            seen.add(place);
          }
          if (!cells.includes(place as never)) {
            whole(element.value, `${place} ${named(element)}`);
          }
        }
      }

      // Nothing of it ran, and nothing of it is an element, a link or the page's title.
      if ("ran" in globalThis) {
        faults.push("a script of a text ran");
      }
      if (document.title.includes(mark)) {
        faults.push(`the page's title holds a text: ${short(document.title)}`);
      }
      const became = document.querySelector('img[src="x"], [href*="elsewhere.example"], [href^="javascript"], [onerror]');
      if (became) {
        faults.push(`a text became ${named(became)}`);
      }
      for (const one of document.querySelectorAll("script, style")) {
        if (/ran=1|\{display:none\}/.test(one.textContent ?? "") && !one.closest("[data-plain]")) {
          faults.push(`a text became ${named(one)}`);
        }
      }
      if (getComputedStyle(document.body).display === "none") {
        faults.push("a style of a text hides the page");
      }
      return { faults, seen: [...seen].sort() as Place[], held: [...held].sort() as Place[] };
    },
    { mark: MARK, made: [...MADE], cells: [...cells], heard: [...heard] },
  );
}
