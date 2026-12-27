// Snapshot mode on the page (#1986; WTERM-10 of the web monitor acceptance
// documents): over all of the page but an open palette, the key row and what
// is told at once lies a picture of it (picture.ts), whose text can be
// selected with the mouse, and the session runs on beneath. When it is on and
// what ends it is decided in frozen.ts, and the view does both.
//
// What lies beneath the picture is inert: neither the mouse nor the keyboard
// nor a screen reader reaches it, and so no program does either. The button of
// the sessions and commands stays in use on a touch device, whose only way to
// a command it is.
import { Frozen } from "./frozen";
import { Picture } from "./picture";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The parts of the page that the picture is of, in their order. The key row stays in use: its keys end the mode. */
const PARTS = [
  "sidebar",
  "show-drawers",
  "header",
  "terminal",
  "take-control",
  "too-large",
  "vacant",
  "annotations-drawer",
  "strip",
].map((id) => `#${id}`);

/** What lies beneath the picture: its parts, and of the two with the button of the sessions and commands all but that. */
const BENEATH = [
  ...PARTS.filter((part) => !["#header", "#strip"].includes(part)),
  "#header > .tools",
  "#header > .items > :not(#header-sessions)",
  "#strip > :not(#strip-sessions)",
];

/** A toast that waits for the mode to end. An announcement shows over the picture, and is not in it. */
const TOAST = '#toast:not([data-kind="announcement"])';

/** Whether the control text, which says that the mode is on, is read whole somewhere on the page. */
function said(): boolean {
  const texts = [...document.querySelectorAll("#header-items .control, #strip-items .control")];
  return texts.some((text) => text.getClientRects().length > 0 && text.scrollWidth <= text.clientWidth);
}

export class SnapshotMode extends Frozen {
  private readonly host = element("picture");
  private readonly picture: Picture;

  constructor(signal: AbortSignal) {
    super();
    this.picture = new Picture(this.host, signal);
  }

  /** The text to copy: what is selected in the picture, or all of it. */
  get text(): string {
    return this.picture.text;
  }

  /** The selection has been copied, and is ended. */
  unmarks(): void {
    this.picture.unmarks();
  }

  /** Shows the picture of the page as it is now, once the page says that the mode is on. It has the keyboard. */
  takes(): void {
    const { host, picture } = this;
    element("picture-notice").hidden = said();
    host.hidden = false;
    picture.takes([...document.querySelectorAll<HTMLElement>([...PARTS, TOAST].join())]);
    this.covers(true);
    this.focus();
  }

  /** Gives the picture the keyboard. */
  focus(): void {
    this.host.focus({ preventScroll: true });
  }

  /** The mode is off, and nothing of the picture is left. Whether it was on. */
  override ends(): boolean {
    const on = super.ends();
    if (on) {
      this.picture.clear();
      this.host.hidden = true;
      element("picture-notice").hidden = true;
      this.covers(false);
    }
    return on;
  }

  /** Whether the keyboard is in the picture, or nowhere. */
  get focused(): boolean {
    return [this.host, document.body].includes(document.activeElement as HTMLElement);
  }

  /** The parts of the page lie beneath the picture, or no longer. */
  private covers(covers: boolean): void {
    for (const part of document.querySelectorAll<HTMLElement>(BENEATH.join())) {
      part.inert = covers;
    }
  }
}
