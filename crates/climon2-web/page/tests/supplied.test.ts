// WTERM-03 of the web monitor acceptance documents, in the page's own code,
// as evidence for the threat model's THR-07: text that the page did not write
// is shown as its characters, in a place that the page names.
//
// The second half reads the page's source. It is the page's own list of text
// sinks: every statement that writes text into the document. Each is either
// one of the functions of supplied.ts, which names its place, or is counted
// here, in a file that says only the page's own words or writes into a place
// that it declared. A later statement that is neither fails here. The Page
// test of WTERM-03 (tests/supplied.spec.ts of the Page tests) shows hostile
// text in each place of `PLACES`, and finds none of it anywhere else.
import { expect, test } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { PLACES, filled, labelled, plain, sink, undirected } from "../src/supplied";

/** An element as far as the functions use one: what was set on it. */
class Part {
  attributes: Record<string, string> = {};
  textContent: string | null = "before";
  value = "before";
  setAttribute(name: string, value: string) {
    this.attributes[name] = value;
  }
}

test("WTERM-03: a text is set as the text of its place, which keeps its writing direction to itself", () => {
  const part = new Part();
  plain(part, "toast", "<b>bold</b> \u202eback");
  expect(part.textContent).toBe("<b>bold</b> \u202eback");
  expect(part.attributes).toEqual({ "data-plain": "toast", dir: "auto" });
  // Where there is none, nothing is left of what stood there.
  for (const none of [null, undefined, ""]) {
    part.textContent = "before";
    plain(part, "toast", none);
    expect(part.textContent).toBe("");
  }
  expect(part.value).toBe("before");
});

test("WTERM-03: a field holds a text as its value", () => {
  const field = new Part();
  filled(field, "links-field", "<i>name</i>");
  expect(field.value).toBe("<i>name</i>");
  expect(field.attributes).toEqual({ "data-plain": "links-field", dir: "auto" });
  for (const none of [null, undefined]) {
    field.value = "before";
    filled(field, "links-field", none);
    expect(field.value).toBe("");
  }
  expect(field.textContent).toBe("before");
});

test("WTERM-03: a place that its caller writes is named, and nothing of it is changed", () => {
  const rows = new Part();
  expect(sink(rows, "picture")).toBe(rows);
  expect(rows.attributes).toEqual({ "data-plain": "picture" });
  expect([rows.textContent, rows.value]).toEqual(["before", "before"]);
});

test("WTERM-03: what a browser shows or says of an element is set as the attributes named, and no other", () => {
  const button = new Part();
  labelled(button, "sessions-row-said", "one\ntwo", "title", "aria-label");
  expect(button.attributes).toEqual({ "data-plain-said": "sessions-row-said", title: "one\ntwo", "aria-label": "one\ntwo" });
  const other = new Part();
  labelled(other, "passkey-said", "x", "aria-label");
  expect(other.attributes).toEqual({ "data-plain-said": "passkey-said", "aria-label": "x" });
  expect(other.textContent).toBe("before");
});

test("WTERM-03: a text inside a sentence of the page's loses every character that changes the direction of writing, and nothing else", () => {
  const directs = ["\u061c", "\u200e", "\u200f", "\u202a", "\u202b", "\u202c", "\u202d", "\u202e", "\u2066", "\u2067", "\u2068", "\u2069"];
  for (const one of directs) {
    expect(undirected(`a${one}b${one}`)).toBe("ab");
  }
  expect(undirected(directs.join(""))).toBe("");
  // Their neighbours, and text in a script that is written from the right, stay.
  const kept = "\u061b\u061d\u200d\u2010\u2029\u202f\u2065\u206a <b>שלום</b> عربى";
  expect(undirected(kept)).toBe(kept);
});

const SOURCE = join(import.meta.dir, "../src");

/**
 * What a mutation run writes into each file that it mutates. Such a file
 * is not as it was written, and is read in every other run.
 */
const REWRITTEN = /\bstryMutAct_\w+\(/;

/** The page's source files but supplied.ts, each without its comments, and those that a mutation run rewrote apart. */
function read(): { written: [name: string, code: string][]; rewritten: string[] } {
  const files = readdirSync(SOURCE).filter((name) => name.endsWith(".ts") && name !== "supplied.ts");
  const all = files.sort().map((name): [string, string] => {
    const text = readFileSync(join(SOURCE, name), "utf8");
    return [name, text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "")];
  });
  return {
    written: all.filter(([, code]) => !REWRITTEN.test(code)),
    rewritten: all.filter(([, code]) => REWRITTEN.test(code)).map(([name]) => name),
  };
}

/** The page's source files as they were written. */
function sources(): [name: string, code: string][] {
  return read().written;
}

/** The attributes that say nothing: a state, a kind, or a name of the page's own for another element. */
const STATES = [
  "role|type|class|id|tabindex|hidden|inert|dir|autocomplete|autocorrect|autocapitalize|spellcheck|enterkeyhint|inputmode",
  "data-\\w+(?:-\\w+)*",
  "aria-(?:selected|current|checked|pressed|expanded|hidden|disabled|controls|activedescendant|haspopup|modal|live|invalid)",
  "aria-(?:describedby|labelledby|orientation|multiline|readonly|valuenow|valuemin|valuemax|atomic|busy|owns|keyshortcuts)",
].join("|");

/** A text that is written out in the source, which is the page's own by itself. */
const WORDS = String.raw`\s*"[^"\n]*"\s*[;)]`;

/** A statement that writes text into the document, or has the browser show some, other than words written out there. */
const WRITES = [
  new RegExp(String.raw`\.(?:textContent|innerText|title|placeholder|alt|value|ariaLabel|ariaDescription)\s*=(?!=)(?!${WORDS})`, "g"),
  new RegExp(String.raw`\bsetAttribute\(\s*(?!"(?:${STATES})"\s*,)(?!"[\w-]+",${WORDS})`, "g"),
  /\bcreateTextNode\(|\bnew Text\(/g,
  /\.showNotification\(|\bnew Notification\(/g,
  /\.(?:append|prepend|before|after|replaceChildren|replaceWith|insertAdjacentText)\((?=[^\n]*["`])/g,
];

/** What turns text into markup, script, a style sheet or an address that the page opens. The page has none of it. */
const MARKUP = [
  /innerHTML|outerHTML|insertAdjacentHTML|document\.write|DOMParser|createContextualFragment|srcdoc|setHTML/,
  /\.href\s*=|\beval\(|new Function\(|insertRule|adoptedStyleSheets/,
  /createElement\("(?:a|script|style|iframe|img|link|object|embed|base|form)"\)/,
];

/**
 * The files with statements that write text otherwise than by supplied.ts,
 * how many each has, and why none of them is a place of `PLACES`.
 */
const OWN: Record<string, [writes: number, why: string]> = {
  "annotation-text.ts": [2, "the fields of the place annotations-field, which the drawer declares"],
  "annotations-drawer.ts": [2, "that a field is not saved, and the role of the sheet"],
  "bar.ts": [1, "what the page says of a lost connection, and when it was last told something"],
  "browsers-panel.ts": [5, "the names of a card's facts and buttons, whether it is connected, and how many browsers there are"],
  "colour-picker.ts": [3, "the names of the sixteen colours, which the page has itself"],
  "compose-panel.ts": [2, "what the user typed into the composer, and that it waits"],
  "copy-grid.ts": [1, "a wide cell of the place copy-cell, which the grid declares"],
  "copy-panel.ts": [1, "what the page says of a snapshot and of what is marked in it"],
  "frame.ts": [2, "what the button that collapses the sidebar does"],
  "history.ts": [1, "the button to the newest row: Live or End"],
  "input.ts": [1, "what the user's own input method is composing"],
  "items.ts": [2, "how many relay links are down, counted by the page"],
  "key-row.ts": [2, "the names of the key row's keys, which the page has itself"],
  "keys-panel.ts": [14, "the web monitor's commands, their groups and keys, which no session, relay or browser supplies, in the page's sentences"],
  "large-list.ts": [2, "what the search says, and a colour by its name of sixteen"],
  "links-dialog.ts": [2, "the title and the button of the dialog's form"],
  "list.ts": [1, "the attributes of the button that edits annotations, written out where it is made"],
  "notifications-panel.ts": [1, "the page's words on notifications and its fixed example of one"],
  "pair-dialog.ts": [3, "the pairing code, the time it has left and the check number: digits and letters that the web monitor made"],
  "pairing-page.ts": [2, "the digits the user typed, and the check number that the web monitor made"],
  "palette-panel.ts": [4, "the letters of a command's name, which the web monitor has, and what the search says"],
  "passkeys-panel.ts": [4, "the day a passkey was added, how many there are, and that one is waited for"],
  "picture.ts": [4, "the text nodes of the place picture, which the picture declares"],
  "row-editor.ts": [4, "the names of the key row's keys, and what the editor says of them"],
  "screen-reader.ts": [1, "the keys that lead out of the terminal, in the page's sentence"],
  "search.ts": [1, "what the user typed into a search field"],
  "sheet.ts": [1, "the title of the open panel, one of the page's own"],
  "sound.ts": [1, "the pitch of the bell's tone: a number of the page's own, which no document shows"],
  "toast-box.ts": [1, "the dot between a toast's name and the rest"],
  "upgraded.ts": [1, "what the user typed and had not saved, for them to copy after an upgrade"],
  "view.ts": [2, "the page's title, which holds a count and no text of a session, and the cue that a prefix waits"],
  "worker.ts": [1, "a notification, which the device draws: the web monitor cleans and cuts its title (WPUSH-09 at Page shows it as text)"],
};

test("WTERM-03: the page has nothing that turns text into markup, script, a style sheet or a link", () => {
  const found = sources().filter(([, code]) => MARKUP.some((one) => one.test(code)));
  expect(found.map(([name]) => name)).toEqual([]);
});

test("WTERM-03: every statement that writes text into the document names its place, or is counted as the page's own words", () => {
  const counted = sources()
    .map(([name, code]) => [name, WRITES.reduce((sum, write) => sum + (code.match(write)?.length ?? 0), 0)] as const)
    .filter(([, writes]) => writes > 0);
  // One more in a file is a new text sink. Where it shows text of a session,
  // a relay, a machine, another browser, a daemon or the web monitor, it is
  // written with a function of supplied.ts and its place is added to
  // WTERM-03's Page test. Where it says the page's own words, it is counted.
  const { rewritten } = read();
  const own = Object.entries(OWN).filter(([name]) => !rewritten.includes(name));
  expect(Object.fromEntries(counted)).toEqual(Object.fromEntries(own.map(([name, [writes]]) => [name, writes])));
  for (const [name, [, why]] of Object.entries(OWN)) {
    expect(why.length, name).toBeGreaterThan(20);
  }
});

/** The arguments of the call in `code` whose opening bracket is just before `from`. */
function given(code: string, from: number): string[] {
  const all: string[] = [];
  let depth = 0;
  let start = from;
  for (let at = from; depth >= 0; at += 1) {
    const one = code[at];
    depth += Number("([{".includes(one)) - Number(")]}".includes(one));
    if (depth < 0 || (depth === 0 && one === ",")) {
      all.push(code.slice(start, at).trim());
      start = at + 1;
    }
  }
  return all;
}

test("WTERM-03: each place of the list is written somewhere, and each use names its place in words", () => {
  const used = new Set<string>();
  for (const [name, code] of sources()) {
    const names = /import \{([^}]*)\} from "\.\/supplied";/.exec(code)?.[1].split(",").map((one) => one.trim()) ?? [];
    const calls = names.filter((one) => one !== "undirected" && one !== "");
    for (const call of calls.length > 0 ? code.matchAll(new RegExp(`(?<![.\\w])(?:${calls.join("|")})\\(`, "g")) : []) {
      const [, place] = given(code, call.index + call[0].length);
      expect(place, `${name}: ${call[0]}`).toMatch(/^"[a-z-]+"$/);
      used.add(place.slice(1, -1));
    }
  }
  expect(new Set(PLACES).size).toBe(PLACES.length);
  // A file that a mutation run rewrote is not read, and its places are not missed.
  const places: readonly string[] = PLACES;
  expect([...used].filter((place) => !places.includes(place))).toEqual([]);
  expect(read().rewritten.length > 0 ? [] : places.filter((place) => !used.has(place))).toEqual([]);
});
