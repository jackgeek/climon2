// Draws both layouts and hears what the user does with them: the sidebar, the
// header, and the ways back to what is closed or hidden. The panels
// (sheet.ts), the sessions list in one of them (large-list.ts) and the strip
// of the phone layout (strip.ts) draw themselves. What each does to the
// layout is decided in layout.ts, and what the header says in header.ts.
import type { Annotating } from "./annotating";
import type { Annotation } from "./annotation-text";
import { AnnotationsDrawer } from "./annotations-drawer";
import { Awake } from "./awake";
import { beside } from "./browsing";
import type { Choices } from "./choices";
import { type Aim, type Command, commands, hint, spelled, stands, unable } from "./commands";
import { ComposePanel, type Around as Composing } from "./compose-panel";
import { CopyPanel, type Around as Copying } from "./copy-panel";
import { DeletePanel } from "./delete-panel";
import { DrawerHeight } from "./drawer-height";
import { type Entry, HEADER } from "./fit";
import { drawFonts, hearsFonts } from "./font-buttons";
import { type KeyboardLock, fullScreen } from "./full-screen";
import { Gestures } from "./gestures";
import { covers, gives, keeps, leaves } from "./frozen";
import { cue, fault, type Facts, header, strip } from "./header";
import { draw as drawInPlace } from "./in-place";
import { Items } from "./items";
import { Jump } from "./jump";
import { KeyRow } from "./key-row";
import { KeysPanel } from "./keys-panel";
import { type Layout, type Place } from "./layout";
import { LargeList } from "./large-list";
import { LinksDialog } from "./links-dialog";
import { draw as drawSlot } from "./links-slot";
import { draw } from "./list";
import type { Marked } from "./marked";
import type { Bindings, Relay, Result, Row, Selection, Setup } from "./messages";
import { PalettePanel } from "./palette-panel";
import { cleared, type Panel } from "./panels";
import { isMac } from "./pointer";
import type { Change } from "./rebinding";
import { slot, trouble } from "./relays";
import { type Does, type Place as Keyboard, Router } from "./router";
import type { Scope } from "./routing";
import { RowEditor } from "./row-editor";
import { lines } from "./rows";
import { settings } from "./settings";
import { Sheet } from "./sheet";
import { enters as entersSidebar, hears as hearsSidebar } from "./sidebar";
import type { Taken } from "./snapshot";
import { SnapshotMode } from "./snapshot-mode";
import { Spot } from "./spot";
import { Strip } from "./strip";
import { TakeControl } from "./take";
import { title } from "./title";
import { type Known, unlisted } from "./vacant";
import { type Between, returned, watched } from "./viewing";
import { hearsWays } from "./ways";
import { fits, hears as hearsWindow } from "./window";
import { zooms } from "./zoom";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What the view asks of the rest of the page. */
export type Page = Composing & Copying & {
  /** The IDs of the commands that the user ran from the palette, the latest first. */
  recent: string[];
  /** Whether what the user just did is thrown away, for the connection is lost. The user is told so. */
  thrown(): boolean;
  /** The user chose `session`. Whether the web monitor is asked for it. */
  choose(session: string): boolean;
  /** The user runs Copy session clipboard on `session`: the browser's write of its copy begins before this returns. */
  copies(session: string | null): void;
  /** Whether the browser has a function that writes the device's clipboard. */
  writes(): boolean;
  /** What is selected in the session's terminal. */
  marked(): Pick<Marked, "any" | "text" | "clear">;
  /** The user runs Copy selection: the browser's write of `text` begins before this returns. Whether it ended well. */
  gives(text: string): Promise<boolean>;
  /** The user asked for the attention jump: the request's number. */
  jump(): number;
  /** The user asked for control of `session` on its take control screen: the request's number. */
  take(session: string): number;
  /** The user came back to `session` from browsing the sessions. */
  acknowledge(session: string): void;
  /** The user confirmed the Delete of `session`, which was offered as `offer`: the request's number. */
  remove(session: string, offer: string): number;
  /** What of a session's annotations the user edits. It outlives this view. */
  annotating: Annotating;
  /** The user changes the keys of the commands: the request's number. */
  rebinds(this: void, change: Change): number;
  /** The user asks for a pairing with a relay or a change to one, as a request of `type` with `fields`: its number. */
  links(this: void, type: string, fields: Record<string, string | null>): number;
  /** The user closed the dialog of a pairing of another browser, which cancels the pairing. */
  unpair(): void;
  /** Tells the user `text`, over the session. */
  says(this: void, text: string): void;
  /** Tells the user none of `texts` any more. */
  unsays(this: void, texts: string[]): void;
  /** Has a screen reader say `text`, which is not shown. */
  announces(text: string): void;
  /** Sends the session `keys`, as if they were typed. */
  types(keys: string): void;
  /** Has the document and then the session's terminal hear `press`, which the page made. Whether nothing took it. */
  presses(press: KeyboardEvent): boolean;
  /** Has the session's terminal hear a copy of `press`, which a keyboard made elsewhere on the page. Whether nothing took it. */
  passes(press: KeyboardEvent): boolean;
  /** Gives the session the keyboard. */
  focus(): void;
  /** What covers the session, or where the keyboard is, may have changed. */
  presents(): void;
  /** The session's text is `pixels` large now. */
  sizes(pixels: number): void;
  /** What a screen reader is given of the session may have changed, or whether the bell is on. */
  exposes(now: Choices["now"], told: Told): void;
  /** The user holds an edge that changes the session's room, or let go of it. */
  holds(held: boolean): void;
};

/** A device that is used by a finger first, and has no keyboard of its own (resolution #916). */
const TOUCH = "(pointer: coarse) and (hover: none)";

/** What the web monitor told that the view shows. */
export type Told = Known & {
  /** Whether the user is scrolled back in the session's history. */
  back: boolean;
  /** Whether the connection is lost: then this is the last that was told, and nothing is asked. */
  lost: boolean;
  /** Whether a pairing of another browser that this browser started is under way: its dialog is open then. */
  pairing: boolean;
  /** How many connected sessions need attention. */
  attention: number;
  /** The relays that the monitor remembers, and whether changes to them are not followed. */
  relays: Relay[];
  unfollowed: boolean;
  /** The keys of the commands. */
  bindings: Bindings | undefined;
  /** Why each command that cannot run now for the selected session cannot, by its ID. */
  unavailable: ReadonlyMap<string, string>;
};

export class View {
  private readonly heard = new AbortController();
  private readonly take: TakeControl;
  private readonly wide: MediaQueryList;
  private readonly touch = matchMedia(TOUCH);
  private readonly gestures = new Gestures(this.heard.signal);
  private readonly list = new LargeList(
    {
      choose: (session) => this.chosen(session),
      remove: (session) => this.asksDelete(session),
      more: (session) => this.annotates(undefined, session),
      wrong: (row) => fault(row, this.told.selection),
    },
    this.heard.signal,
  );
  private readonly sheet = new Sheet(
    {
      held: () => this.layout.panels.sheet ?? this.drawer.at,
      tab: (panel) => this.turns(panel),
      close: () => this.closes(),
      outside: () => this.links.typing || this.closes(),
    },
    this.heard.signal,
  );
  private readonly palette: PalettePanel;
  private readonly jump: Jump;
  /** What a command of the palette is run on: what its key would have been for as the palette opened. */
  private aim: Aim = { target: null, selected: null };
  private readonly compose: ComposePanel;
  private readonly copy: CopyPanel;
  private readonly deletion: DeletePanel;
  private readonly drawer: AnnotationsDrawer;
  /** What had the keyboard before the annotations drawer. */
  private before: Spot | undefined;
  /** Whether the session keeps its size, as it does under the annotations sheet. */
  private keeps = false;
  private readonly items: Items;
  /** Whether the header and the strip may name a key. */
  private readonly showsHints: boolean;
  /** Whether the header is to have the links slot. */
  private slotted = false;
  private readonly strip: Strip;
  private readonly keyRow = new KeyRow(
    {
      presses: (press) => this.presses(press),
      types: (text) => this.types(text),
      announces: (text) => this.page.announces(text),
    },
    this.heard.signal,
  );
  private readonly rowEditor = new RowEditor((row) => this.prefers("key_row", row), this.heard.signal);
  private readonly keys = new KeysPanel(
    {
      changes: (change) => (this.page.thrown() ? undefined : this.page.rebinds(change)),
      changed: () => this.draw(),
    },
    isMac(navigator.platform),
    this.heard.signal,
  );
  private readonly links = new LinksDialog(
    { asks: (type, fields) => (this.page.thrown() ? undefined : this.page.links(type, fields)), changed: () => this.draw(), close: () => this.closes() },
    isMac(navigator.platform),
    this.heard.signal,
  );
  private readonly mode = new SnapshotMode(this.heard.signal);
  /** Whether a key that ended Snapshot mode is on its way to the session, and is nobody else's. */
  private passing = false;
  private readonly awake = new Awake(async () => navigator.wakeLock.request("screen"));
  /** Whether the keyboard went to the session last, whose terminal may not have been on the page. */
  private awaited = false;
  private readonly router: Router;
  /** What the page does for each command that can run (commands.ts), on what it is run on. */
  private readonly commands: Record<string, ((aim: Aim) => void) | undefined> = {
    palette: () => this.opens("commands"),
    "keys.list": () => this.opens("keys"),
    "attention.jump": () => {
      if (!this.page.thrown()) {
        this.jump.asks();
      }
    },
    "clipboard.copy": ({ target }) => this.page.copies(target),
    "selection.copy": () => void this.copies(),
    "session.snapshot": () => this.snaps(),
    "links.open": () => this.linked(),
    "sessions.focus": () => this.browses(),
    "sessions.large": () => this.opens("sessions"),
    "sessions.collapse": () => this.collapses(),
    "sessions.next": () => this.goesOn(1),
    "sessions.previous": () => this.goesOn(-1),
    "drawers.toggle": () => {
      const goes = this.layout.hidden || this.drawer.closes();
      this.moved(goes ? this.layout.drawers() : undefined);
    },
    "focus.next": () => this.crosses(1),
    "focus.previous": () => this.crosses(-1),
    "session.annotations": ({ target }) => this.annotates(this.layout.wide ? "name" : undefined, target),
    "session.rename": ({ target }) => this.annotates("name", target),
    "session.colour": ({ target }) => this.annotates("colour", target),
    "session.note": ({ target }) => this.annotates("note", target),
    "session.revert_field": () => this.drawer.reverts(),
    "session.delete": ({ target }) => this.asksDelete(target),
    "session.take_control": () => this.takeControl(),
    "session.send_prefix": () => this.page.types(this.router.prefix),
    "session.send_key": () => {
      // The keyboard may have come back from the palette since the last look, which would drop it.
      this.looks();
      this.router.sendNext();
    },
    "bell.toggle": () => this.bells(),
    "mode.direct": () => this.prefers("key_mode", "direct"),
    "mode.prefixed": () => this.prefers("key_mode", "prefixed"),
    "web.compose": () => this.opens("compose"),
    "web.copy": () => this.opens("copy"),
    "web.font_smaller": () => this.enlarges(-1),
    "web.font_larger": () => this.enlarges(1),
    "web.screen_reader": () => this.prefers("screen_reader_mode", !this.choices.now.screen_reader_mode),
    "web.settings": () => this.opens("this-browser"),
  };

  constructor(
    private readonly layout: Layout,
    private readonly choices: Choices,
    private readonly page: Page,
    private told: Readonly<Told>,
    private readonly setup: Setup,
  ) {
    this.router = new Router(choices.now.key_mode, isMac(navigator.platform));
    this.wide = matchMedia(`(min-width: ${setup.wide_from_px}px)`);
    this.items = this.headed(setup.header_items ?? HEADER);
    this.strip = new Strip((by) => this.goesOn(by), () => this.annotates(undefined, this.told.selection?.session ?? null), setup.strip_items, this.heard.signal);
    settings(setup);
    this.take = new TakeControl((session) => page.take(session));
    this.jump = new Jump(
      () => page.jump(),
      () => this.lands(),
    );
    this.palette = new PalettePanel(
      {
        recent: page.recent,
        unable: (command) => this.unable(command, this.aim),
        keys: (command) => spelled(command, choices.now.key_mode, this.told.bindings?.prefix ?? ""),
        stands: (command) => stands(command, choices.now.bell),
        // The panel closes first: what a command does is done where the user was.
        runs: ({ id }) => {
          const { aim } = this;
          this.closes();
          this.does(id, aim);
        },
      },
      this.heard.signal,
    );
    this.showsHints = setup.show_key_hints;
    this.compose = new ComposePanel(page, () => this.closes(), this.heard.signal);
    this.copy = new CopyPanel(
      page,
      choices,
      () => layout.touch,
      // The dialog of a pairing may lie over it by now.
      () => {
        if (layout.panel === "copy") {
          this.closes();
        }
      },
      this.heard.signal,
    );
    this.deletion = new DeletePanel(
      (session, offer) => page.remove(session, offer),
      () => this.moved(layout.close()),
      this.heard.signal,
    );
    this.drawer = new AnnotationsDrawer(
      page.annotating,
      {
        holds: page.holds,
        draws: () => this.draw(),
        closes: () => this.closesDrawer(),
        covered: () => layout.panel !== undefined,
      },
      new DrawerHeight(choices),
      this.heard.signal,
    );
    this.hears();
    const changes = { arranges: () => this.arranges(), sizes: () => this.sizes(), draws: () => this.draw() };
    hearsWindow(changes, [this.wide, this.touch], this.heard.signal);
    fits();
    layout.arranged(this.wide.matches, this.touch.matches);
    this.renewed();
  }

  /** The web monitor told everything anew. With no session shown the page opens on its sessions list, unless a panel is open. */
  renewed(): void {
    const { layout } = this;
    this.deletion.renews();
    this.keys.renews();
    this.jump.renews();
    // The bar goes, and cannot keep the keyboard.
    if (element("lost").contains(document.activeElement)) {
      this.moved(layout.panel ? "panel" : layout.home);
    } else {
      this.draw();
    }
    if (this.told.selection?.session === null && !layout.panel) {
      this.goes(layout.begins(this.spot));
    }
    this.selected();
  }

  /** The web monitor told the selection. */
  selected(): void {
    if (this.told.selection?.session) {
      this.moved(this.layout.arrived(document.activeElement === document.body));
    }
  }

  /** The terminal is on the page: it gets the keyboard now, if that went to the session before. */
  ready(): void {
    if (this.awaited) {
      this.page.focus();
    }
  }

  /** The session of the page can be typed into now, or no longer. */
  composes(): void {
    const { session = null } = this.told.selection ?? {};
    this.compose.draw(this.layout.panels.has("compose"), session, this.told.lost);
  }

  /** The snapshot that the page was asked for came to `taken`. */
  copied(taken: Taken): void {
    this.copy.came(taken);
    this.draw();
  }

  /**
   * `text` came for the session with no key press. Whether it is typed: not
   * where a prefix waited for it and it is a command's key, nor where a
   * modifier of the key row made another key of it.
   */
  typed(text: string): boolean {
    this.thaws("session");
    return !this.keyRow.takes(text) && !this.routed(() => this.router.text(text));
  }

  /** Whether the next character that the user makes on a touch device is a key: it follows a prefix or a modifier of the key row. */
  get awaits(): boolean {
    return this.layout.touch && (this.keyRow.holds || this.router.sentOn);
  }

  /** The key row pressed `press`: the sidebar has it if it has the keyboard, and else the session. */
  private presses(press: KeyboardEvent): void {
    const at = this.within() ? document.activeElement : null;
    if (at ? at.dispatchEvent(press) : this.page.presses(press)) {
      // Nothing took it, as while the connection is lost.
      this.page.thrown();
    }
  }

  /** The key row made `text` of a key: a capital, or nothing. */
  private types(text: string): void {
    if (text && !this.routed(() => this.router.text(text))) {
      this.thaws("session");
      this.page.types(text);
      this.page.thrown();
    }
  }

  /**
   * Take control of the session whose take control screen is shown, as its
   * button does: the keyboard is the session's once it is shown. With no
   * such screen, and while the connection is lost, it does nothing.
   */
  private takeControl(): void {
    if (this.take.screen(this.told.selection) && !this.page.thrown()) {
      this.take.press(this.told.selection);
      this.moved("session");
    }
  }

  /**
   * The web monitor answered a request: Take control can be pressed again.
   * What the user is told of a Delete that was refused or a jump that went
   * nowhere, if this is one.
   */
  answered(result: Result): string | undefined {
    this.take.answered(result.id);
    this.drawer.answered(result);
    this.keys.answered(result);
    this.links.answered(result);
    this.draw();
    return this.deletion.answered(result) ?? this.jump.answered(result);
  }

  /**
   * The user goes to `session` from a toast, or with null to the sessions
   * list from the notification that says more occurred. One that is not
   * listed any more has the sessions list open in its place.
   */
  visits(session: string | null): void {
    const there = this.rows.some((row) => row.session === session);
    if (session !== null && there) {
      this.page.choose(session);
    }
    this.lands(there);
  }

  /**
   * The page goes to a session that is asked for by now, if that is `there`:
   * every panel closes, a confirmation unanswered, and the session has the
   * keyboard. Only the dialog of a pairing stays, over the session. The
   * annotations drawer or sheet closes too, once it has saved.
   */
  private lands(there = true): void {
    const { layout } = this;
    this.thaws();
    // With nothing to close, a touch device keeps its keyboard as it is.
    let place = layout.touch && !this.drawer.at ? undefined : layout.home;
    if (cleared(layout, this.drawer)) {
      place = layout.home;
    }
    if (there || layout.panel) {
      this.moved(layout.panel ? undefined : place);
    } else {
      this.opens("sessions");
    }
  }

  /** Monitor links (`links.open`). From a toast it opens on the relay called `name`, in place of every panel but the dialog of a pairing. */
  linked(name?: string): void {
    this.thaws();
    if (name !== undefined) {
      cleared(this.layout, this.drawer);
    }
    this.links.opens(name);
    this.opens("links");
  }

  /** What of the view is between the user and the session. */
  get between(): Omit<Between, "over"> {
    return { snapshot: this.mode.on, panel: this.layout.panel !== undefined, sidebar: this.within(), annotations: this.drawer.at !== undefined };
  }

  /** Discards what it holds of the user's sessions, and hears nothing more. */
  close(): void {
    this.heard.abort();
    while (this.layout.close()) {
      // Each panel holds something of a session's.
    }
    this.drawer.close();
    this.mode.ends();
    const nothing = { rows: undefined, selection: undefined, starting: null, incomplete: null, small: false, relays: [], attention: 0 };
    this.told = { ...this.told, ...nothing, back: false, pairing: false };
    this.draw();
    settings(undefined);
    element("view").hidden = true;
    element("view").classList.add("empty");
  }

  /**
   * The items of the header, in the order of `entries`. The links slot is
   * not among them: it has its place beside the toolbar, with which it folds
   * (resolution #1139, item 16), and shows if `entries` has it.
   */
  private headed(entries: Entry[]): Items {
    const row = entries.filter(({ item }) => item !== "links");
    this.slotted = row.length !== entries.length;
    return new Items(element("header-items"), "", row);
  }

  private get rows(): Row[] {
    return this.told.rows ?? [];
  }

  /** Whether the keyboard is in the sidebar. */
  private within(): boolean {
    return element("sidebar").contains(document.activeElement);
  }

  /** What has the keyboard now. */
  private get spot(): Spot {
    return new Spot((document.activeElement ?? document.body) as HTMLElement);
  }

  /** What Snapshot mode's picture is of: it ends once the page shows another session, or this one no longer live. */
  private get about(): (string | null | undefined)[] {
    const { session, view } = this.told.selection ?? {};
    return [session, view];
  }

  /** Whether Snapshot mode is on. */
  get snapshot(): boolean {
    return this.mode.on;
  }

  /** Draws everything as it is now, and has the screen kept on for it or not. */
  draw(): void {
    if (this.mode.on && !this.mode.holds(this.about)) {
      this.thaws();
      return;
    }
    document.title = title(this.told.attention);
    this.awake.wants(watched(this.told, document.visibilityState === "visible"));
    const { layout } = this;
    const { panels, shown, sidebar, wide } = layout;
    const collapsed = sidebar === "collapsed";
    if (this.told.pairing !== panels.has("pair")) {
      // The dialog of a pairing is open for as long as the web monitor says that one is under way.
      this.moved(this.told.pairing ? layout.open("pair", this.spot) : layout.close());
      return;
    }
    this.keys.draw(panels.open.includes("keys"), this.told.bindings, layout.touch);
    this.links.draw(panels.open.includes("links"), this.told);
    // The confirmation of a change to the keys, or of a Forget, is open for as long as it is asked.
    const asked = ([["rebind", this.keys.asks], ["forget", this.links.asks]] as const).find(([panel, asks]) => asks !== panels.has(panel));
    if (asked) {
      this.moved(asked[1] ? layout.open(asked[0], this.spot) : layout.close());
      return;
    }
    element("view").hidden = false;
    element("view").classList.remove("empty");
    element("view").classList.toggle("phone", !wide);
    this.gestures.allows(zooms(layout.touch, { width: innerWidth, height: innerHeight }, this.setup.wide_from_px, this.choices.now.phone_zoom));
    element("sidebar").hidden = !shown.sidebar;
    element("sessions").hidden = !this.told.rows;
    element("sessions").classList.toggle("compact", !collapsed);
    element("sidebar").classList.toggle("collapsed", collapsed);
    element("sidebar").style.width = collapsed ? "53px" : `${layout.width(innerWidth)}px`;
    const swap = collapsed ? "Expand sessions" : "Collapse sessions";
    element("collapse").title = swap;
    element("collapse").setAttribute("aria-label", swap);
    element("header").hidden = !shown.header;
    element("show-sessions").hidden = sidebar !== "closed";
    element("show-drawers").hidden = !shown.wayBack;
    element("strip").hidden = !shown.strip;
    this.keyRow.draw(shown.keyRow, this.choices.now.key_row, this.told.bindings?.prefix ?? "", this.told.lost);
    // The key row has the way to the sessions where there is one. It needs
    // no button for a keyboard that a device has by itself.
    element("strip-sessions").hidden = shown.keyRow;
    element("strip-keyboard").hidden = !shown.keyRow;
    element("touch-keyboard").hidden = !shown.keyRow;
    this.fonts();
    this.page.exposes(this.choices.now, this.told);
    this.looks();
    const deleting = panels.has("delete");
    if (this.deletion.draw(deleting, this.rows, this.told.lost) !== deleting) {
      // Its session is gone, or is being deleted from elsewhere.
      this.moved(layout.close());
      return;
    }
    const typing = this.drawer.at;
    this.drawer.draw(this.rows, this.told.selection?.session ?? null, this.told.lost, wide);
    if (typing && !this.drawer.shown && wide) {
      // It closed, or its session is gone.
      this.moved(this.back);
      return;
    }
    const sheet = this.drawer.shown && !wide;
    if (sheet !== panels.has("annotations")) {
      const place = sheet ? layout.open("annotations", this.spot) : layout.shuts("annotations");
      // A field that has the keyboard keeps it.
      this.moved(this.drawer.at ? undefined : place);
      return;
    }
    if (sheet !== this.keeps) {
      // An on-screen keyboard that comes for the sheet goes with it.
      this.keeps = sheet;
      this.page.holds(sheet);
    }
    this.sheet.draw(panels.open, !wide);
    this.composes();
    this.rowEditor.draw(panels.has("key-row"), this.choices.now.key_row);
    this.copy.draw(panels.has("copy"), this.told.selection, this.told.lost);
    this.list.arranged(!wide);
    const { selection, back, incomplete, relays, unfollowed } = this.told;
    const selected = selection?.session ?? null;
    const deleted = this.deletion.done(this.told.rows);
    draw(element("sessions"), this.rows, {
      selected,
      deleted,
      choose: (session) => this.chosen(session),
      lines,
      refuge: element("sessions"),
    });
    if (panels.has("sessions")) {
      this.list.told(this.rows, selected, unlisted(this.told), deleted);
    } else {
      this.list.close();
      this.palette.close();
      this.keys.close();
    }
    if (panels.open.includes("commands")) {
      this.palette.draw(commands(this.told.bindings));
    }
    const row = this.rows.find((row) => row.session === selected);
    const mode = this.choices.now.key_mode;
    const facts: Facts = { row, selection, snapshot: this.mode.on, back, mode, waits: this.router.waits, incomplete, relays, unfollowed, hint: this.showsHints ? hint(this.told.bindings, mode) : "" };
    for (const id of ["prefix", "strip-prefix"]) {
      // Before the items, which have the room that it leaves.
      element(id).textContent = cue(facts);
      element(id).hidden = !facts.waits;
    }
    this.items.draw(header(facts), { row, links: "" });
    drawSlot(slot(relays, selected, unfollowed), this.slotted);
    this.strip.draw(strip(facts), { row, links: trouble(relays, unfollowed)?.says ?? "" });
    drawInPlace(this.told, this.take.screen(selection));
  }

  /** Draws the session's text at the size that this layout has, and the buttons that change it. */
  private fonts(): void {
    drawFonts(this.layout);
    this.page.sizes(this.layout.fontSize);
  }

  /** The user chose `session`. A choice that is thrown away leaves everything as it is. */
  private chosen(session: string): void {
    if (this.page.choose(session)) {
      this.thaws();
      this.moved(this.layout.chose());
    }
  }

  /** The user asks to delete `session`, in the sidebar or in a panel. The confirmation opens over it. */
  private asksDelete(session: string | null): void {
    if (session !== null && !this.page.thrown() && this.deletion.opens(this.rows.find((row) => row.session === session))) {
      this.moved(this.layout.open("delete", this.spot));
    }
  }

  /**
   * The user edits the `field` of the annotations of `session`, on which the
   * drawer opens, or in the phone layout the sheet: that gives the keyboard to
   * what every panel does if no field is named. One that has the keyboard
   * stays on its session.
   */
  private annotates(field: Annotation | undefined, session: string | null): void {
    const row = this.rows.find((row) => row.session === session);
    if (row && !this.drawer.at) {
      this.before = this.spot;
      if (this.layout.wide) {
        this.choices.choose("drawers_hidden", false);
      }
      this.drawer.opens(row, session === this.told.selection?.session);
      this.moved();
    }
    if (field) {
      this.drawer.enter(field);
    }
    this.awaited = false;
  }

  /** The user closes the annotations drawer or sheet. It has the keyboard until it is gone, for it may stay and warn. */
  private closesDrawer(): void {
    this.drawer.closes();
    this.moved();
  }

  /** Where the keyboard goes from the annotations drawer when that closes. */
  private get back(): Place | Spot {
    const { before, layout } = this;
    return before?.there(layout.touch) ? before : layout.home;
  }

  /** The user goes to the session `by` rows on, by a swipe along the strip or a key. The keyboard stays where it is. */
  private goesOn(by: 1 | -1): void {
    const session = beside(this.rows, this.told.selection?.session ?? null, by);
    if (session !== null) {
      this.page.choose(session);
    }
  }

  /** The layout changed, and the keyboard goes to `place`, if it moves. */
  private moved(place?: Place | Spot): void {
    this.draw();
    this.awaited = place ? place === "session" : this.awaited;
    if (this.mode.on && place && place !== "panel") {
      // The picture has the keyboard for as long as it is there.
      this.mode.focus();
    } else if (place instanceof Spot) {
      place.focus();
    } else if (place === "session") {
      this.page.focus();
    } else if (place === "sidebar") {
      entersSidebar();
    } else if (place === "panel" && this.layout.panel) {
      this.sheet.enter(this.layout.panel, this.layout.touch);
    } else if (place === "rest") {
      element("key-sessions").focus();
    }
    this.page.presents();
  }

  /**
   * The user came back from the sessions list or the sidebar, and the
   * keyboard goes to `place`. The page has said what it shows by then.
   */
  private returns(place?: Place | Spot): void {
    this.moved(place);
    const session = returned(this.told.selection);
    if (session !== undefined) {
      this.page.acknowledge(session);
    }
  }

  /** The user closes the top panel. */
  private closes(): void {
    if (this.layout.panel === "annotations") {
      this.closesDrawer();
      return;
    }
    // What closing a panel leaves unanswered is cancelled.
    const cancels = { pair: () => this.page.unpair(), rebind: () => this.keys.cancels(), forget: () => this.links.cancels() };
    cancels[this.layout.panel as keyof typeof cancels]?.();
    const browsed = this.layout.panel === "sessions";
    const place = this.layout.close();
    if (browsed) {
      this.returns(place);
    } else {
      this.moved(place);
    }
  }

  /** The user turns Snapshot mode on or off. */
  private snaps(): void {
    if (this.thaws(this.layout.home)) {
      return;
    }
    // What was selected in the session is ended by it, and is in no picture.
    this.page.marked().clear();
    this.mode.begins(this.about);
    this.draw();
    this.mode.takes();
    this.page.presents();
  }

  /** Ends Snapshot mode, if it is on. The keyboard goes to `place` if the picture has it. Whether it was on. */
  private thaws(place: Place = this.layout.home): boolean {
    const { focused } = this.mode;
    const on = this.mode.ends();
    if (on) {
      this.moved(focused ? place : undefined);
    }
    return on;
  }

  /** Copy selection: the text selected in the picture or all of its text, or what is selected in the session. */
  private async copies(): Promise<void> {
    const from = this.mode.on ? this.mode : this.page.marked();
    const { text } = from;
    // The browser may take its time, and the user may select something else.
    if ((await this.page.gives(text)) && from.text === text) {
      if (from === this.mode) {
        this.mode.unmarks();
      } else {
        this.page.marked().clear();
      }
    }
  }

  /** Runs the command `id`, which can run now, on `aim`. Any other command than those of Snapshot mode ends that first. */
  private does(id: string, aim: Aim): void {
    if (!keeps(id)) {
      this.thaws();
    }
    this.commands[id]?.(aim);
  }

  /** The window or the device may ask for another layout. What had the keyboard may be gone with it. */
  private arranges(): void {
    const { layout } = this;
    const focused = document.activeElement;
    layout.arranged(this.wide.matches, this.touch.matches);
    this.sizes();
    const lost = focused?.getClientRects().length === 0;
    this.moved(lost ? (layout.panel ? "panel" : layout.home) : undefined);
  }

  /** Draws the page at its new size, with the chosen tab in sight. */
  private sizes(): void {
    this.thaws();
    fits();
    this.draw();
    if (this.layout.panel) {
      this.sheet.sees(this.layout.panel);
    }
  }

  /** Has the sidebar's drag and `+` and `-` keys, its commands and buttons heard. */
  private hears(): void {
    const { layout, page } = this;
    const { signal } = this.heard;
    document.addEventListener(
      "keydown",
      (event) => {
        if (this.pressed(event)) {
          event.preventDefault();
          event.stopPropagation();
        }
      },
      { capture: true, signal },
    );
    // Before the paste itself is sent.
    document.addEventListener(
      "paste",
      (event) => {
        this.routed(() => ({ used: false, types: this.router.pasted(this.keyboard) }));
        // One that comes to the picture is the session's, and ends Snapshot mode.
        if (!this.layout.panel && this.thaws("session") && !element("terminal").contains(event.target as Node)) {
          event.preventDefault();
          event.stopPropagation();
          if (!page.thrown()) {
            page.inserts(event.clipboardData?.getData("text/plain") ?? "");
          }
        }
      },
      { capture: true, signal },
    );
    // A press on the session while the keyboard is in a drawer brings it
    // back, and is used up by that: the program hears nothing of it.
    document.addEventListener(
      "mousedown",
      (event) => {
        const typing = this.drawer.at !== undefined;
        if ((typing || this.within()) && (event.target as Element).closest("#terminal")) {
          event.preventDefault();
          event.stopPropagation();
          if (typing) {
            this.moved("session");
          } else {
            this.returns("session");
          }
        }
      },
      { capture: true, signal },
    );
    // A click on a button leaves the keyboard where it is, and so does a
    // touch of the strip, the key row and what lies round a sheet.
    element("view").addEventListener(
      "mousedown",
      (event) => {
        if ((event.target as Element).closest("button, .palette_hint, #header-items .label, #strip, #key-row, #scrim")) {
          event.preventDefault();
        }
      },
      { signal },
    );
    // A button pressed by the keyboard has it, and may be gone afterwards.
    // The browser counts no click then.
    const pressed = (id: string, run: () => Place | undefined) =>
      element(id).addEventListener(
        "click",
        ({ detail }) => {
          const place = run();
          this.moved(detail === 0 ? place : undefined);
        },
        { signal },
      );
    pressed("collapse", () => {
      layout.collapse();
      return undefined;
    });
    pressed("show-sessions", () => layout.sessions(false, this.spot));
    // The keyboard that pressed it is the session's once it is shown.
    pressed("take-control-button", () => {
      this.take.press(this.told.selection);
      return "session";
    });
    pressed("show-drawers", () => layout.drawers());
    const raises = () => {
      // The session may have the keyboard focus while the on-screen
      // keyboard is put away. Only a new focus brings it up then.
      (document.activeElement as HTMLElement | null)?.blur();
      page.focus();
    };
    for (const button of ["strip-keyboard", "touch-keyboard"]) {
      element(button).addEventListener("click", raises, { signal });
    }
    hearsWays(
      {
        opens: (panel) => this.opens(panel),
        annotates: () => this.annotates("name", this.told.selection?.session ?? null),
        links: () => this.linked(),
        closes: () => this.closes(),
      },
      signal,
    );
    hearsFonts((by) => this.enlarges(by), signal);
    const { keyboard } = navigator as Navigator & { keyboard?: KeyboardLock };
    const buttons = ["full-screen", "key-full-screen"].map(element);
    fullScreen({ document, keyboard, buttons, touch: () => layout.touch, says: page.says, unsays: page.unsays }, signal);
    hearsSidebar(
      layout,
      {
        rows: () => this.rows,
        returns: () => this.returns("session"),
        searches: () => this.opens("sessions"),
        remove: (session) => this.asksDelete(session),
        holds: page.holds,
        draws: () => this.draw(),
      },
      signal,
    );
  }

  /** A key was pressed, on a keyboard or by the key row. Whether that is used up. A key of the row is the session's wherever the keyboard is, but in the sidebar. */
  private pressed(event: KeyboardEvent): boolean {
    const { keyRow, keyboard } = this;
    if (this.passing) {
      return false;
    }
    if (this.layout.panel === "keys" && this.keys.captures(event)) {
      return true;
    }
    const made = keyRow.made(event);
    if (!made && keyboard === "session" && keyRow.joins(event)) {
      return true;
    }
    const place = made && keyboard !== "sidebar" ? "session" : keyboard;
    const does = this.hearsKey(() => this.router.press(event, place, this.inside, made));
    if (place === "session" && !this.layout.panel && leaves(event, does) && this.thaws("session") && !does.used) {
      return this.passes(event);
    }
    return does.used;
  }

  /** The session has `press`, which ended Snapshot mode, as if it had been pressed there. Whether that is used up here. */
  private passes(press: KeyboardEvent): boolean {
    if (element("terminal").contains(press.target as Node)) {
      return false;
    }
    this.passing = true;
    const free = this.page.passes(press);
    this.passing = false;
    const text = free ? gives(press) : "";
    if (text) {
      this.page.types(text);
    }
    // What nothing took is the browser's, as the key by which it pastes.
    return !free || text !== "";
  }

  /** Where the keyboard is, for the keys. */
  private get keyboard(): Keyboard {
    if (this.mode.on && !this.layout.panel) {
      return "session";
    }
    if (element("terminal").contains(document.activeElement)) {
      return "session";
    }
    if (this.within()) {
      return "sidebar";
    }
    return document.activeElement?.matches("textarea, input[type=text]") ? "text" : "elsewhere";
  }

  /** The element whose own keys act now: the annotations drawer that has the keyboard, or the take control screen while neither a panel nor the sidebar has the keys. */
  private get inside(): Scope | undefined {
    if (this.drawer.at) {
      return "annotations_editor";
    }
    const asking = this.take.screen(this.told.selection) !== undefined && !this.layout.panel && !this.within();
    return asking ? "placeholder" : undefined;
  }

  /** What a command that is asked for now is run on: its target is the highlighted row's session while the sidebar has the keyboard. */
  private get aimed(): Aim {
    const at = document.activeElement as HTMLElement | null;
    const selected = this.told.selection?.session ?? null;
    return { target: this.within() ? (at?.dataset.session ?? null) : selected, selected };
  }

  /** Why `command` cannot run on `aim` now, if it cannot. */
  private unable(command: Command, aim: Aim): string | undefined {
    const { layout, told } = this;
    return unable(command, aim, {
      told: told.unavailable,
      selected: told.selection?.session ?? null,
      listed: (session) => this.rows.some((row) => row.session === session),
      wide: layout.wide,
      enlarges: (by) => layout.enlarges(by),
      editing: this.drawer.at !== undefined,
      lost: told.lost,
      clipboard: this.page.writes(),
      marked: this.page.marked().any,
      snapshot: this.mode.on,
    });
  }

  /** The keys go by what was told and chosen last. What they are for: the selected session, what covers it, and whether this web view controls it. */
  private looks(): void {
    const { session, view, control } = this.told.selection ?? {};
    // A session that is drawn anew at another size is controlled all the while.
    const held = control === "restoring" ? "controlling" : control;
    const target = [session, view, held, this.layout.panel, this.within(), this.drawer.at !== undefined].join(" ");
    if (this.router.at(this.told.bindings, this.choices.now.key_mode, target)) {
      this.keyRow.drops();
    }
  }

  /** Does what `router` says becomes of what the user did. Whether that is used up. */
  private routed(router: () => Does): boolean {
    return this.hearsKey(router).used;
  }

  /** The same, and what `router` says. */
  private hearsKey(router: () => Does): Does {
    this.looks();
    const { waits } = this.router;
    const does = router();
    const { run, types } = does;
    if (types) {
      this.page.types(types);
    }
    if (run !== undefined) {
      this.runs(run);
    }
    if (this.router.waits !== waits) {
      this.draw();
    }
    return does;
  }

  /**
   * Runs the command `id` by its key, if it can run now. Under a panel only
   * three do: the palette, to which every panel gives way but a confirmation
   * and the annotations sheet; the attention jump, but not under the dialog of
   * a pairing; and Revert field in the annotations sheet.
   */
  private runs(id: string): void {
    const { panel } = this.layout;
    if (panel && id === "palette") {
      this.gives(panel);
      return;
    }
    const acts = !panel || (id === "attention.jump" && panel !== "pair") || (id === "session.revert_field" && panel === "annotations");
    const command = commands(this.told.bindings).find((command) => command.id === id);
    if (acts && command && this.unable(command, this.aimed) === undefined) {
      this.does(id, this.aimed);
    }
  }

  /** `panel` gives way to the palette: it turns its sheet to that tab, or closes as by its button. Closing a confirmation would answer it, and in the annotations sheet nothing else acts (resolution #1138, item 31). */
  private gives(panel: Panel): void {
    if (panel === "sessions" || panel === "keys") {
      this.turns("commands");
      this.sheet.enter("commands", this.layout.touch);
    } else if (!["commands", "annotations", "delete", "rebind", "forget", "pair"].includes(panel)) {
      this.closes();
      this.opens("commands");
    }
  }

  /** Open sessions drawer (`sessions.focus`). */
  private browses(): void {
    const place = this.layout.sessions(this.within(), this.spot);
    if (place === "session") {
      this.returns(place);
    } else {
      this.goes(place);
    }
  }

  /** Focus next area (`by` 1) and Focus previous area (-1): round the session, the sidebar and an open annotations drawer. From the session both go to the sidebar. */
  private crosses(by: 1 | -1): void {
    if (this.within() && by > 0 && this.drawer.shown) {
      this.drawer.enter();
    } else if (this.within()) {
      this.returns("session");
    } else if (this.drawer.at && by > 0) {
      this.moved("session");
    } else {
      this.goes(this.layout.sessions(false, this.spot));
    }
  }

  /** Toggle collapsed sessions drawer, which the phone layout has not. The keyboard stays where it is. */
  private collapses(): void {
    if (this.layout.wide) {
      this.layout.collapse();
      this.moved();
    }
  }

  /** The user chose `value` for the preference `name`. */
  private readonly prefers: Choices["choose"] = (name, value) => {
    this.choices.choose(name, value);
    this.draw();
  };

  /** Toggle bell: turns it on or off in every web view, and says so. Not while the connection is lost, for that would undo it. */
  private bells(): void {
    if (!this.page.thrown()) {
      const on = !this.choices.now.bell;
      this.prefers("bell", on);
      this.page.says(on ? "Bell on" : "Bell off");
    }
  }

  /** Makes the session's text `by` pixels larger, where it can be. */
  private enlarges(by: number): void {
    this.thaws();
    this.layout.enlarge(by);
    this.draw();
  }

  /** Opens `panel`, unless a panel is open. */
  private opens(panel: Panel): void {
    if (!this.layout.panel) {
      if (!covers(panel)) {
        this.thaws();
      }
      this.aim = this.aimed;
      this.goes(this.layout.open(panel, this.spot));
    }
  }

  /** A command had the keyboard go to `place`. A sheet of the sessions that it opened has a new search and a new query. */
  private goes(place?: Place): void {
    if (place === "panel" && this.layout.panels.has("sessions")) {
      this.draw();
      this.list.open(this.rows, this.told.selection?.session ?? null);
      this.palette.open();
      this.keys.open();
    }
    this.moved(place);
  }

  /** Another tab of the open sheet. The search and the highlight of the sessions list stay, and the palette's commands are for the highlighted session. */
  private turns(panel: Panel): void {
    if (this.layout.panel === "sessions") {
      this.aim = { ...this.aimed, target: this.list.highlighted };
    }
    this.layout.open(panel, this.spot);
    this.moved();
    this.sheet.keeps(panel);
  }
}
