// The two layouts: what of each shows, and what each command does to it
// (resolutions #241, #916, #1137 and #1139; WUI-01, WUI-02 and WUI-04 of the
// web monitor acceptance documents). The page's width alone chooses between
// them, and a touch device gets the key row in both. The choices of the wide
// layout are web view preferences, which every web view shares: the phone
// layout neither uses nor changes them. Which panel is open is this page's
// alone, and the same in both layouts.
import type { Choices } from "./choices";
import type { Preferences } from "./messages";
import { ALL, type Panel, Panels } from "./panels";
import type { Spot } from "./spot";

/** The least width of the expanded sidebar, in CSS pixels, as all here are. */
export const SIDEBAR_LEAST = 160;
/** What the sidebar leaves of the page, where there is that much. */
export const SESSION_LEAST = 320;
/** How far one key press moves the sidebar's edge. */
export const STEP = 16;

/** The least and the largest size of the session's text (resolution #1142, item 28). */
const FONT_LEAST = 6;
const FONT_MOST = 40;

export type Sidebar = Preferences["sidebar"];

/**
 * A place that can have the keyboard. At `rest` it is on a control that
 * takes no text, so that no on-screen keyboard comes up.
 */
export type Place = "session" | "sidebar" | "panel" | "rest";

/** The parts of the page around the session. */
export type Part = "sidebar" | "header" | "wayBack" | "strip" | "keyRow";

/** The greatest width of the expanded sidebar on a page `room` wide. */
export function widest(room: number): number {
  return Math.max(SIDEBAR_LEAST, room - SESSION_LEAST);
}

/** The width of a sidebar that is to be `width` wide, on a page `room` wide. */
function fitted(width: number, room: number): number {
  return Math.max(SIDEBAR_LEAST, Math.min(Math.round(width), widest(room)));
}

export class Layout {
  /** Whether the page has the wide layout, and not the phone layout. */
  wide = true;
  /** Whether the device is touch-primary: it is used by a finger first. */
  touch = false;
  /** The width to which the user has dragged the sidebar, until they let go. */
  private dragged: number | undefined;
  /** Whether the panel opened last is the sessions list that the page opened with, and none that the user opened. */
  private began = false;
  /** Whether a session was shown. */
  private had = false;

  constructor(
    private readonly choices: Choices,
    /** The panels that are open over the session. */
    readonly panels = new Panels<Panel, Spot>(ALL),
  ) {}

  /** Whether the header and the sidebar are hidden. */
  get hidden(): boolean {
    return this.choices.now.drawers_hidden;
  }

  /** What the sidebar is when it is not hidden. */
  get sidebar(): Sidebar {
    return this.choices.now.sidebar;
  }

  /** The panel that covers the session, if one is open. */
  get panel(): Panel | undefined {
    return this.panels.top;
  }

  /** Which parts of the page show. */
  get shown(): Record<Part, boolean> {
    const { wide, touch } = this;
    const drawers = wide && !this.hidden;
    return {
      sidebar: drawers && this.sidebar !== "closed",
      header: drawers,
      wayBack: wide && this.hidden,
      strip: !wide,
      keyRow: touch,
    };
  }

  /**
   * Where the keyboard is when nothing else has it: in the session, but not
   * where that would bring up an on-screen keyboard that nobody asked for.
   */
  get home(): Place {
    return this.touch ? "rest" : "session";
  }

  /** The page is `wide` or not, on a `touch` device or not. */
  arranged(wide: boolean, touch: boolean): void {
    this.wide = wide;
    this.touch = touch;
  }

  /** The width of the expanded sidebar on a page `room` wide. */
  width(room: number): number {
    return fitted(this.dragged ?? this.choices.now.sidebar_width, room);
  }

  /** The preference that holds the size of the session's text in this layout. */
  private get font(): "font_size_wide" | "font_size_phone" {
    return this.wide ? "font_size_wide" : "font_size_phone";
  }

  /** The size of the session's text. */
  get fontSize(): number {
    return this.choices.now[this.font];
  }

  /** Whether the session's text can be `by` pixels larger, or smaller if negative. */
  enlarges(by: number): boolean {
    const size = this.fontSize + by;
    return size >= FONT_LEAST && size <= FONT_MOST;
  }

  /** Makes the session's text `by` pixels larger in this layout, where it can be. */
  enlarge(by: number): void {
    if (this.enlarges(by)) {
      this.choices.choose(this.font, this.fontSize + by);
    }
  }

  /**
   * Open sessions drawer (`sessions.focus`), with the keyboard `within` the
   * sidebar or not. The expanded sidebar that has the keyboard collapses,
   * and the keyboard goes to the session. In every other state the sidebar
   * shows, expanded and with the keyboard in it: only Hide all drawers hides
   * it. The phone layout has no drawer, and opens the sessions list, with
   * the keyboard at `from`. Returns where the keyboard goes.
   * Under a panel it does nothing, as every command here but `open`.
   */
  sessions(within: boolean, from: Spot): Place | undefined {
    if (this.panel) {
      return undefined;
    }
    return this.wide ? this.drawer(within) : this.open("sessions", from);
  }

  private drawer(within: boolean): Place {
    if (!this.hidden && within && this.sidebar === "expanded") {
      this.set("collapsed");
      return "session";
    }
    this.choices.choose("drawers_hidden", false);
    this.set("expanded");
    return "sidebar";
  }

  /** Swaps the expanded and the collapsed sidebar. The keyboard stays where it is. */
  collapse(): void {
    this.set(this.sidebar === "collapsed" ? "expanded" : "collapsed");
  }

  /**
   * Hide all drawers (`drawers.toggle`): hides them, or brings them back as
   * they were. The phone layout has none, and its strip stays.
   */
  drawers(): Place | undefined {
    if (this.panel || !this.wide) {
      return undefined;
    }
    this.choices.choose("drawers_hidden", !this.hidden);
    return "session";
  }

  /**
   * The page has opened and has no session (WSEL-03): it opens on the
   * sessions list, with the keyboard at `from`. A sidebar that shows is one.
   * Returns where the keyboard goes.
   */
  begins(from: Spot): Place | undefined {
    if (this.shown.sidebar) {
      return undefined;
    }
    const place = this.open("sessions", from);
    this.began = true;
    return place;
  }

  /**
   * A session is shown, with the keyboard `free` or not: nothing on the page
   * has it. The list that the page opened with is not needed any more. The
   * first session gets a free keyboard, but not on a touch device. Returns
   * where the keyboard goes.
   */
  arrived(free: boolean): Place | Spot | undefined {
    const first = !this.had;
    this.had = true;
    if (this.began) {
      return this.close();
    }
    return first && free && !this.touch ? "session" : undefined;
  }

  /** Opens `panel`, with the keyboard at `from`. Another tab of an open sheet takes its place. */
  open(panel: Panel, from: Spot): Place {
    this.began = false;
    this.panels.show(panel, from);
    return "panel";
  }

  /**
   * Closes the top panel and returns where the keyboard goes: to what had it
   * before, or where that cannot have it to the panel under this one, and to
   * the session where there is none.
   */
  close(): Place | Spot | undefined {
    const from = this.panels.close();
    if (!from || from.there(this.touch)) {
      return from;
    }
    return this.panel ? "panel" : this.home;
  }

  /** Closes `panel`, over which another may lie: that one stays, and keeps the keyboard. Else returns where the keyboard goes. */
  shuts(panel: Panel): Place | Spot | undefined {
    if (this.panel === panel) {
      return this.close();
    }
    this.panels.drops(panel);
    return undefined;
  }

  /**
   * The user chose a session, in a panel, which closes, or beside the
   * session. Returns where the keyboard goes: on a touch device the
   * on-screen one is down until the user asks for it.
   */
  chose(): Place {
    this.panels.close();
    return this.home;
  }

  /** The user drags the sidebar's edge, which is at `width` now. */
  drag(width: number, room: number): void {
    this.dragged = fitted(width, room);
  }

  /** The user let go of the edge, so the width is chosen. */
  drop(): void {
    this.choices.choose("sidebar_width", this.dragged ?? this.choices.now.sidebar_width);
    this.dragged = undefined;
  }

  /** The drag was taken from the user, and chose nothing. */
  cancel(): void {
    this.dragged = undefined;
  }

  /** Makes the expanded sidebar `by` pixels wider, as it is on a page `room` wide. */
  widen(by: number, room: number): void {
    if (this.sidebar === "expanded") {
      this.choices.choose("sidebar_width", fitted(this.width(room) + by, room));
    }
  }

  /** Nothing here chooses `closed`. One that an earlier page or the user's file left so stays closed until it is opened. */
  private set(sidebar: Exclude<Sidebar, "closed">): void {
    this.choices.choose("sidebar", sidebar);
  }
}
