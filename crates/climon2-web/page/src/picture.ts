// Draws the picture of Snapshot mode (#1986; WTERM-10): the parts of the page
// as they are now, in plain elements that nothing changes afterwards. A
// button's text cannot be selected, nor can a field's from outside it, and
// the page has parts whose text is not to be selected at all. So the picture
// has none of those elements, no ID and no class, but what each looks like.
//
// It holds only what is seen. A text that is out of sight, that the page cuts
// or that is there for a screen reader alone is not in it (picture-text.ts).
// It is the one place that has what the page showed: `clear` leaves nothing.
import { type Box, type Piece, beside, inside, joined, outside, shown, within } from "./picture-text";
import { sink } from "./supplied";

/** What of the look of an element is copied, but for its place and its size. */
const LOOKS = [
  "background-clip background-color background-image background-origin background-position background-repeat background-size",
  "border-bottom-color border-bottom-left-radius border-bottom-right-radius border-bottom-style border-bottom-width",
  "border-left-color border-left-style border-left-width border-right-color border-right-style border-right-width",
  "border-top-color border-top-left-radius border-top-right-radius border-top-style border-top-width box-shadow color",
  "direction filter font-family font-size font-style font-weight letter-spacing line-height opacity overflow-wrap",
  "outline-color outline-offset outline-style outline-width",
  "padding-bottom padding-left padding-right padding-top text-align text-decoration-color text-decoration-line",
  "text-decoration-style text-overflow text-transform unicode-bidi vertical-align visibility white-space",
].flatMap((names) => names.split(" "));

/** What is copied of an element that the stylesheet adds, which says nowhere where it is. */
const ADDED = [...LOOKS, ..."bottom display height left position right top transform width".split(" ")];

/** What the page has for a screen reader, or for its own ends. */
const UNSEEN = ".unseen, #reader-rows, .xterm-helpers, .xterm-char-measure-element, style";

/** The element of a row of the session, in whose rows many texts look the same. */
const ROWS = ".xterm-rows";

/** A text of the picture, and what it is a piece of. */
type Written = Omit<Piece, "text"> & { node: Text; box: Box };

/** The looks `names` of `style`, as a style of its own. */
function looks(style: CSSStyleDeclaration, names: readonly string[]): string {
  return names.map((name) => `${name}:${style.getPropertyValue(name)}`).join(";");
}

/** The characters of `text`, with where each is on the page. */
function characters(text: Text): { text: string; box: Box }[] {
  const range = document.createRange();
  let at = 0;
  return [...text.data].map((character) => {
    range.setStart(text, at);
    at += character.length;
    range.setEnd(text, at);
    return { text: character, box: range.getBoundingClientRect() };
  });
}

export class Picture {
  private written: Written[] = [];
  private line = 0;
  /** What was selected in it last. A field that takes the keyboard, as the palette's, takes the document's selection too. */
  private marked: Range | undefined;
  /** The looks of the texts in the session's rows that were read, by what gives an element its look there. */
  private readonly read = new Map<string, string>();

  /** `host` is empty while there is no picture. */
  constructor(
    private readonly host: HTMLElement,
    signal: AbortSignal,
  ) {
    // Whatever text a part of the page showed, the picture has as text nodes, in elements that it makes itself.
    sink(host, "picture");
    document.addEventListener("selectionchange", () => this.selected(), { signal });
    // The browser's own Copy gives the same text.
    host.addEventListener(
      "copy",
      (event) => {
        event.clipboardData?.setData("text/plain", this.text);
        event.preventDefault();
      },
      { signal },
    );
    host.addEventListener("focus", () => this.marks(), { signal });
  }

  /** Makes the picture of `parts` of the page as they are now, each over the ones before it. */
  takes(parts: readonly HTMLElement[]): void {
    const { host } = this;
    this.clear();
    const room = host.getBoundingClientRect();
    for (const part of parts) {
      this.draws(part, host, room, room);
    }
    this.read.clear();
  }

  /** Leaves nothing of it. */
  clear(): void {
    this.host.replaceChildren();
    this.marked = undefined;
    this.written = [];
    this.line = 0;
  }

  /** The text that is selected in it, and all of its text when none is. */
  get text(): string {
    const { marked, written } = this;
    const pieces = written.map(({ node, line, cells }) => ({ text: node.data, line, cells }));
    if (!marked) {
      return joined(pieces);
    }
    return joined(
      written
        .filter(({ node }) => marked.intersectsNode(node))
        .map(({ node, line, cells }) => {
          const from = marked.startContainer === node ? marked.startOffset : 0;
          const to = marked.endContainer === node ? marked.endOffset : node.length;
          return { text: node.data.slice(from, to), line, cells };
        }),
    );
  }

  /** Nothing is selected in it any more. */
  unmarks(): void {
    if (this.marked) {
      this.marked = undefined;
      document.getSelection()?.removeAllRanges();
    }
  }

  /** The document's selection changed. One that is not of the picture is somebody else's. */
  private selected(): void {
    const selection = document.getSelection();
    const range = selection?.rangeCount ? selection.getRangeAt(0) : undefined;
    if (range?.intersectsNode(this.host) && this.host.hasChildNodes()) {
      const within = this.host.contains(range.commonAncestorContainer);
      if (!range.collapsed) {
        this.marked = range.cloneRange();
      } else if (within) {
        this.marked = undefined;
      }
    }
  }

  /** Selects again what was selected in it. */
  private marks(): void {
    const { marked } = this;
    if (marked) {
      const selection = document.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(marked);
    }
  }

  /**
   * Draws `from`, of the page, in `into`, whose inner edge is at `edge` on
   * the page. Of it only what is in `room` is seen.
   */
  private draws(from: Element, into: HTMLElement, edge: Pick<Box, "left" | "top">, room: Box): void {
    const style = getComputedStyle(from);
    const box = from.getBoundingClientRect();
    if (style.display === "none" || from.matches(UNSEEN) || (box.width > 0 && outside(box, room))) {
      return;
    }
    const stays = style.display.startsWith("inline");
    const copy = from instanceof SVGElement ? (from.cloneNode(true) as SVGElement) : document.createElement(stays ? "span" : "div");
    copy.style.cssText = this.look(from, style);
    if (!stays || copy instanceof SVGElement) {
      copy.style.cssText += `;position:absolute;left:${box.left - edge.left}px;top:${box.top - edge.top}px`;
    }
    if (stays) {
      copy.style.cssText += `;margin-left:${style.marginLeft};margin-right:${style.marginRight}`;
    }
    if (style.display !== "inline") {
      copy.style.cssText += `;box-sizing:border-box;display:${stays ? "inline-block" : "block"};width:${box.width}px;height:${box.height}px;overflow:${style.overflow === "visible" ? "visible" : "hidden"}`;
    }
    if (from.parentElement?.matches(ROWS)) {
      copy.dataset.row = "";
    }
    into.append(copy);
    if (copy instanceof SVGElement) {
      copy.style.cssText += `;color:${style.color};fill:${style.fill};stroke:${style.stroke}`;
      return;
    }
    // What it cuts, it cuts at the inner edge of its frame.
    const inner = {
      left: box.left + Number.parseFloat(style.borderLeftWidth),
      top: box.top + Number.parseFloat(style.borderTopWidth),
      right: box.right - Number.parseFloat(style.borderRightWidth),
      bottom: box.bottom - Number.parseFloat(style.borderBottomWidth),
    };
    this.fills(from, copy, { inner, room: style.overflow === "visible" ? room : within(inner, room), style });
  }

  /** Draws what is in `from` in its `copy`. */
  private fills(from: Element, copy: HTMLElement, at: { inner: Pick<Box, "left" | "top">; room: Box; style: CSSStyleDeclaration }): void {
    const { inner, room, style } = at;
    this.adds(from, "::before", copy);
    if (from instanceof HTMLInputElement || from instanceof HTMLTextAreaElement) {
      const text = new Text(from.value);
      copy.append(text);
      this.writes(text, from.getBoundingClientRect(), false);
      copy.scrollTop = from.scrollTop;
      if (from instanceof HTMLInputElement) {
        // Its one line is in its middle.
        copy.style.lineHeight = `${from.clientHeight - Number.parseFloat(style.paddingTop) - Number.parseFloat(style.paddingBottom)}px`;
      }
    }
    for (const child of from.childNodes) {
      if (child instanceof Element) {
        this.draws(child, copy, inner, room);
      } else if (child instanceof Text && style.visibility === "visible") {
        this.says(child, copy, inner, room, style);
      }
    }
    if (from.parentElement?.matches(ROWS) && !from.textContent) {
      // A blank row of the session is a line too.
      const blank = new Text("");
      copy.append(blank);
      this.writes(blank, from.getBoundingClientRect(), true);
    }
    this.adds(from, "::after", copy);
  }

  /** Writes what is seen of `text`, which looks as `style` says. */
  private says(text: Text, copy: HTMLElement, edge: Pick<Box, "left" | "top">, room: Box, style: CSSStyleDeclaration): void {
    const range = document.createRange();
    range.selectNodeContents(text);
    const box = range.getBoundingClientRect();
    if (range.getClientRects().length === 0) {
      return;
    }
    const seen = inside(box, room) ? text.data : shown(characters(text), room, style.textOverflow === "ellipsis");
    const node = new Text(seen);
    if (/^(block|inline|inline-block|list-item)$/.test(style.display) && !(text.parentElement instanceof HTMLButtonElement)) {
      copy.append(node);
    } else {
      // What sets out its parts by itself sets out a text of its own as one.
      const part = document.createElement("span");
      part.style.cssText = `position:absolute;left:${box.left - edge.left}px;top:${box.top - edge.top}px;white-space:pre`;
      part.append(node);
      copy.append(part);
    }
    if (seen.trim() || text.parentElement?.closest(ROWS)) {
      this.writes(node, box, text.parentElement?.closest(ROWS) != null);
    }
  }

  /** `node`, whose text was at `box`, is the next text of the picture. The `cells` of one row of the session are one line. */
  private writes(node: Text, box: Box, cells: boolean): void {
    const last = this.written.at(-1);
    const same = last && last.cells === cells && (cells ? row(last.node) === row(node) : beside(last.box, box));
    if (!same) {
      this.line += 1;
    }
    this.written.push({ node, box, line: this.line, cells });
  }

  /** Draws what the stylesheet adds to `from` at `where`, if anything. */
  private adds(from: Element, where: "::before" | "::after", copy: HTMLElement): void {
    const style = getComputedStyle(from, where);
    if (["none", "normal", ""].includes(style.content) || style.display === "none") {
      return;
    }
    const part = document.createElement("span");
    part.style.cssText = `box-sizing:${style.boxSizing};${looks(style, ADDED)}`;
    const named = /^attr\((.+)\)$/.exec(style.content);
    const text = new Text(named ? (from.getAttribute(named[1]) ?? "") : style.content.slice(1, -1));
    part.append(text);
    copy.append(part);
    if (text.data) {
      this.writes(text, from.getBoundingClientRect(), false);
    }
  }

  /** What `from` looks like, by its `style`. A session has thousands of texts, and few looks. */
  private look(from: Element, style: CSSStyleDeclaration): string {
    if (!from.parentElement?.parentElement?.matches(ROWS)) {
      return looks(style, LOOKS);
    }
    const key = `${from.className} ${from.getAttribute("style")}`;
    const known = this.read.get(key) ?? looks(style, LOOKS);
    this.read.set(key, known);
    return known;
  }
}

/** The row of the session that `node` of the picture is in: the row's own copy, or a text's in it. */
function row(node: Text): Element | null {
  return node.parentElement?.closest("[data-row]") ?? null;
}
