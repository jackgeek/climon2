// The web view: what the page shows of the web monitor and its sessions,
// from when it is first told to when the browser is signed out. It outlives
// a connection, and lies stale under the lost-connection bar while there is
// none (loss.ts, bar.ts).
//
// All that one connection was told and all that it still has to say is its
// `Link`, and each connection has a new one. What a new one is told is kept
// there, and the user goes on seeing the old, until it has told the whole
// state of the web view, of which the preferences are the last part that the
// page waits for. Then it is there, the view shows it, and the old one's
// picture is gone. The terminal takes input again with the first picture of
// the new one. Whatever the user did in between was thrown away, and what
// they chose on the page alone gives way to what the web monitor says.
//
// What the web view has on the page and holds of the web monitor's goes in
// two ways (resolution #1015, items 6, 10 and 23):
//
// - `empty`, when the page was told nothing for ten minutes (loss.ts). All
//   of it is discarded, and what is on the page is made anew, with nothing
//   in it: `Parts`. The page goes on trying to connect, under the bar, and
//   shows the web view again once a connection has told its state. What
//   outlives that is beside the parts: which page this is, the session it
//   showed last, by which it has its session back, and the user's drafts:
//   what the composer holds, and the annotations that are not saved.
// - `close`, when the browser is signed out or its user leaves the page.
//   Everything goes, the drafts too, and nothing comes back.
//
// A part that shows or holds anything of a session, or anything else that
// the web monitor told, is made in `made` and discarded in `discards`, or
// it is the view's (view.ts) and discarded by its `close`. Then both ways
// reach it. What a connection holds is its `Link`, which goes with it.
import type { Told } from "./around";
import { Acts, hears as hearsActs } from "./acted";
import { Annotating } from "./annotating";
import { Announced } from "./announced";
import type { Bar } from "./bar";
import { Bell, hears as hearsBell } from "./bell";
import { BrowsersPanel } from "./browsers-panel";
import type { Bytes } from "./bytes";
import { Choices } from "./choices";
import { Copies, gives, writer } from "./clipboard";
import { Composer } from "./composer";
import { type Live, type Wire, begin } from "./connection";
import { Emulator } from "./emulator";
import { FirstRun, HINT, LOADED, words } from "./first-run";
import { Following } from "./following";
import { MODES } from "./header";
import { HistoryView } from "./history";
import { HistoryPane } from "./history-pane";
import { Layout } from "./layout";
import { Loss, type Outage, typed } from "./loss";
import { Marked } from "./marked";
import {
  type Browser,
  type Invited,
  type Message,
  type Passkey,
  type Preferences,
  type Setup,
  type Size,
  hello,
  pageId,
} from "./messages";
import { PairDialog } from "./pair-dialog";
import { Answers } from "./paired";
import { NotificationsPanel } from "./notifications-panel";
import { MORE } from "./notified";
import { PasskeysPanel } from "./passkeys-panel";
import { Pasting } from "./pasting";
import type { Change } from "./rebinding";
import { Reports, reported, room, tooSmall } from "./report";
import { Requests } from "./requests";
import { Rows } from "./rows";
import { Said } from "./said";
import { type Fitted, type Opened, opened } from "./screen";
import { MoreContrast } from "./more-contrast";
import { ScreenReader } from "./screen-reader";
import { Settled } from "./settled";
import { type Screen, Showing } from "./showing";
import { ToastBox } from "./toast-box";
import { Toasts } from "./toasts";
import { Arrival } from "./take";
import { Snapshots } from "./snapshot";
import { sound } from "./sound";
import { View } from "./view";
import { POINTER } from "./typed";
import type { Held, Resumed } from "./versions";
import { presence } from "./viewing";
import type { Violations } from "./violations";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** What of the page the web view shares with what comes before and after it. */
export type Around = {
  bar: Bar;
  outage: Outage;
  violations: Violations;
  /**
   * The user has the browser forget its key: it deletes the key and then
   * calls what it is given, which asks the web monitor to revoke this
   * browser.
   */
  forgets: (revoke: () => void) => void;
  /** The number of the notification whose tap opened the page, the first time it is asked for. */
  tapped: () => number | null;
  /** What the page comes back to, if it reloaded itself after an upgrade. */
  resumed: Resumed | null;
};

/** What a screen reader says of a key, a press or a tap that is thrown away while the connection is lost. */
const THROWN = "Not sent: the connection is lost";

/** What a connection has of the web monitor's settings before the web monitor says them. */
const UNSAID: Setup = {
  type: "setup",
  browser: "",
  address: "",
  wide_from_px: 0,
  header_items: null,
  strip_items: null,
  show_key_hints: false,
  notifications: false,
};

/**
 * What the web view has on the page besides its view: the terminal with
 * the session's picture and history, and what lies over it or in a panel.
 * Each holds what it shows, and is discarded with it.
 */
type Parts = {
  announced: Announced;
  following: Following;
  emulator: Emulator;
  marked: Marked;
  pane: HistoryPane;
  contrast: MoreContrast;
  reader: ScreenReader;
  history: HistoryView;
  said: Said;
  toasts: Toasts;
  first: FirstRun;
  toast: ToastBox;
  bell: Bell;
  settled: Settled<Fitted>;
  browsers: BrowsersPanel;
  passkeys: PasskeysPanel;
  notifications: NotificationsPanel;
  dialog: PairDialog;
  /** The terminal on the page, once the web view is shown. */
  screen: Opened;
};

/** Everything of one connection. Nothing of it is ever another's. */
type Link = {
  /** Whether it has ended. It tells nothing more then. */
  over: boolean;
  /** What lets the parts below send, while the connection is there. */
  loss: Loss;
  send: (message: string | Bytes) => void;
  /** What its user does. */
  acts: Acts;
  requests: Requests;
  reports: Reports;
  pasting: Pasting;
  snapshots: Snapshots;
  /** The command Copy session clipboard, which alone asks for the copy that a session's program made. */
  copies: Copies;
  showing: Showing;
  rows: Rows;
  /** What it told of the web view so far. */
  news: Pick<Told, "rows" | "selection" | "starting" | "incomplete" | "attention" | "pairing" | "relays" | "unfollowed" | "bindings" | "unavailable">;
  setup: Setup;
  /** The requests about the paired browsers and a pairing that wait for their result. Their numbers are this connection's. */
  answers: Answers;
  /** The paired browsers, once it told them, and how a pairing that this browser started stands. */
  browsers: readonly Browser[] | undefined;
  passkeys: readonly Passkey[];
  pairing: Invited | null | undefined;
};

/** The web view on the page. */
export type WebView = {
  /**
   * Shows what the web monitor tells on `wire`, on which the page has just
   * answered its challenge. A connection that the user `asked` for is their
   * act, as opening the page is, and says so.
   */
  begins(wire: Wire, asked: boolean): Live;
  /**
   * Discards everything that the web view shows and holds of the web
   * monitor's, and leaves the page with nothing of it. The web view is
   * shown again when a connection has told its state. Which page this is
   * and which session it showed last stay, and so do the user's drafts.
   */
  empty(): void;
  /** The session that it showed last, by its reference. */
  session(): string | null;
  /** What the user typed and has neither inserted nor saved, also once the web view was emptied. */
  held(): Held[];
  /** Discards everything that the web view shows and holds, for good. */
  close(): void;
};

export function webView({ bar, outage, violations, forgets, tapped, resumed }: Around): WebView {
  /** The latest connection: the one that is there or on its way, or was lost last. */
  let link: Link | undefined;
  let shown: { view: View; layout: Layout; choices: Choices; setup: Setup } | undefined;
  /**
   * Which page this is, for the web monitor: by it the page has its session
   * back when it connects again, and another tab does not. It is kept in
   * the page's memory alone, and every web view has its own.
   */
  const id = pageId();
  /**
   * Whether the page has shown a web view, or reloaded itself. From then on
   * it connects again by itself, also once it is emptied: no user opened it
   * anew.
   */
  let resumes = resumed !== null;
  /** The session that the page showed last: its reference, which says nothing of the session. It stays when the page is emptied, and comes with a page that reloaded itself. */
  let session = resumed?.session ?? null;
  /** What the user wrote to be inserted, and what they inserted. It stays when the page is emptied, for it is theirs and nothing that the web monitor told. */
  const composer = new Composer();
  /** The annotations that the user edits. What is not saved of them stays when the page is emptied, by the reference of its session. */
  const annotating = new Annotating({
    thrown: () => thrown(),
    save: (session, field, value) => (link as Link).requests.make("annotations_set", { session, [field]: value }),
    says: (text) => parts.said.say(text),
  });
  /** The commands that the user ran from the palette, by their IDs, the latest first. They stay too. */
  const recent: string[] = [];
  let size: Size | null = null;
  const visible = () => document.visibilityState === "visible";
  const arrival = new Arrival(visible());
  const told: Told = {
    rows: undefined,
    selection: undefined,
    back: false,
    starting: null,
    incomplete: null,
    attention: 0,
    small: false,
    lost: false,
    pairing: false,
    relays: [],
    unfollowed: false,
    bindings: undefined,
    unavailable: new Map(),
  };

  /** What the user just did is thrown away, and they are told: a screen reader says it once for all that is typed in one go. */
  const flashes = () => {
    if (bar.flash()) {
      parts.announced.says(THROWN);
    }
  };
  /** Whether what the user just did is thrown away, for there is no connection. The bar says so. */
  const thrown = () => {
    if (link?.loss.there) {
      return false;
    }
    flashes();
    return true;
  };
  const report = () =>
    reported({
      visible: document.visibilityState === "visible",
      focused: document.hasFocus(),
      // What else comes to lie over the session joins what is said over it.
      presence: shown ? presence({ ...shown.view.between, over: parts.said.shown || parts.toasts.shown }) : "covered",
      size,
      scrolled: told.back,
    });
  const says = () => {
    // What changed what the page shows may have changed what the first-run hint says, and where a toast can be.
    parts.first.looks();
    parts.toasts.places();
    if (link?.loss.there) {
      link.reports.now(report());
    }
  };

  // What the user asks of the paired browsers, and of a pairing of another.
  // Nothing of it is sent while the connection is lost (loss.ts).
  const asks = {
    ask(type: string, fields: object, done?: string) {
      const { answers, requests } = link as Link;
      answers.awaits(requests.make(type, fields), done);
    },
    forget: () =>
      forgets(() => void link?.requests.make("browser_revoke", { browser: link.setup.browser })),
    passkey: () => parts.passkeys.opens(),
    // What the passkeys ask, and what the user is told of it. Their panel asks only while the connection is there.
    make: (type: string, fields: object) => (link as Link).requests.make(type, fields),
    say: (text: string) => parts.said.say(text),
    // The user tapped a notification while the page was open: the web monitor is handed its number.
    tapped(notification: number) {
      if (!thrown()) {
        if (notification === MORE) {
          shown?.view.visits(null);
        }
        link?.send(JSON.stringify({ type: "notification_tap", notification }));
      }
    },
  };

  /** Makes what the web view has on the page, with nothing in it. */
  const made = (): Parts => {
    const announced = new Announced(element("announced"));
    const emulator = new Emulator({
      typed(kind, input) {
        // No mouse reaches a program while Snapshot mode is on, a button that was down before neither.
        if (kind !== POINTER || !shown?.view.snapshot) {
          link?.showing.typed(kind, input);
        }
      },
      made: (text) => shown?.view.typed(text) ?? true,
      awaits: () => shown?.view.awaits ?? false,
      pasted: (text) => link?.showing.pasted(text),
      breaks: () => link?.showing.breaks(),
      reads(place) {
        told.back = place.back;
        history.shows(place);
        shown?.view.draw();
        says();
      },
    });
    const pane = new HistoryPane(element("terminal"), emulator);
    const history = new HistoryView(element("terminal"), emulator, pane);
    const toast = new ToastBox((session) => told.rows?.find((row) => row.session === session), {
      tapped: () => toasts.tapped(),
      dismissed: () => toasts.dismissed(),
      changed: () => toasts.places(),
    });
    const toasts: Toasts = new Toasts(toast, {
      visible: () => document.visibilityState === "visible",
      holds: () => shown?.view.snapshot === true,
      thrown,
      answers(type, id, held) {
        if (id !== HINT) {
          link?.send(JSON.stringify({ type, toast: id, held }));
        } else if (type === "toast_shown") {
          first.appears();
        } else if (type === "toast_dismissed") {
          first.stops();
        }
      },
      again: () => link?.loss.there && link.reports.again(report()),
      changed: says,
      goes: (session) => shown?.view.visits(session),
      links: (name) => shown?.view.linked(name ?? ""),
    });
    const first = new FirstRun({
      words: () => shown && words({ ...shown, now: shown.choices.now, bindings: told.bindings }),
      shows: (toast) => toasts.tells(toast),
      shown() {
        shown?.choices.choose("first_run_hint_shown", true);
        // A toast of the web monitor's may have found no room before it.
        link?.reports.again(report());
      },
    });
    return {
      announced,
      following: new Following((text) => announced.says(text)),
      emulator,
      // An open palette says whether Copy selection can run.
      marked: new Marked(emulator.terminal, () => shown?.view.draw()),
      pane,
      contrast: new MoreContrast(emulator.terminal, element("terminal")),
      reader: new ScreenReader(emulator.terminal),
      history,
      said: new Said(element("said"), says),
      toasts,
      toast,
      bell: new Bell({
        sound,
        focused: () => document.visibilityState === "visible" && document.hasFocus(),
        says: (text) => parts.said.say(text),
      }),
      first,
      settled: new Settled<Fitted>((fitted) => {
        size = room(fitted);
        told.small = tooSmall(fitted);
        link?.showing.fits(!told.small);
        shown?.view.draw();
        says();
      }),
      browsers: new BrowsersPanel(asks, () => shown?.setup ?? link?.setup ?? UNSAID),
      passkeys: new PasskeysPanel(asks),
      notifications: new NotificationsPanel(asks),
      dialog: new PairDialog(asks),
      screen: { measures() {}, close: () => emulator.terminal.dispose() },
    };
  };
  let parts = made();

  /** Discards what the web view has on the page, with all that it shows and holds. */
  const discards = () => {
    const { announced, settled, history, pane, contrast, reader, said, toasts, toast, bell, first, screen, browsers, passkeys, notifications, dialog } = parts;
    settled.stop();
    history.close();
    pane.close();
    said.clear();
    first.stops();
    toasts.clear();
    toast.close();
    screen.close();
    browsers.close();
    passkeys.close();
    notifications.close();
    dialog.close();
    shown?.view.close();
    // After the view, whose last drawing has it on still.
    bell.close();
    contrast.turns(false);
    reader.close();
    announced.clear();
  };

  /** A new connection on `wire`, whose `hello` holds `first`. */
  const linked = (wire: Wire, first: ReturnType<typeof report>): Link => {
    const now = () => Date.now();
    const loss = new Loss(now);
    const send = loss.sends((message: string | Bytes) => {
      wire.send(message);
      acts.sent(message);
    });
    const acts = new Acts(now, send);
    const requests = new Requests(send);
    const pasting = new Pasting(send, () => requests.number(), (text) => parts.said.say(text));
    // A picture of a connection that is lost may still be drawn. It does
    // not have the terminal take input. The terminal is the one that is on
    // the page when it draws.
    const screen: Screen = {
      begin: (columns, rows, begun) => parts.emulator.begin(columns, rows, begun),
      draw: (bytes, drawn) => parts.emulator.draw(bytes, drawn),
      blank: () => parts.emulator.blank(),
      freeze(frozen) {
        if (loss.there) {
          parts.emulator.freeze(frozen);
          shown?.view.composes();
        }
      },
    };
    return {
      over: false,
      loss,
      send,
      acts,
      requests,
      reports: new Reports(first, send),
      pasting,
      snapshots: new Snapshots(
        (type, fields) => requests.make(type, fields),
        send,
        (taken) => shown?.view.copied(taken),
      ),
      copies: new Copies({
        make: (type, fields) => requests.make(type, fields),
        send,
        says: (text) => parts.said.say(text),
      }),
      showing: new Showing(send, screen, pasting, told.lost, told.small),
      rows: new Rows(),
      // The dialog of a pairing stays as it is until this connection says how the pairing stands.
      news: {
        rows: undefined,
        selection: undefined,
        starting: null,
        incomplete: null,
        attention: 0,
        pairing: told.pairing,
        // No relay is known of until this connection says so: a mark is the web monitor's alone.
        relays: [],
        unfollowed: false,
        bindings: undefined,
        unavailable: new Map(),
      },
      answers: new Answers(),
      browsers: undefined,
      passkeys: [],
      pairing: undefined,
      // The web monitor says it before anything else.
      setup: UNSAID,
    };
  };

  /** The browser's write of the device's clipboard, as it is now: none where the browser has no such function. */
  const clipboard = () => writer(navigator.clipboard, globalThis.ClipboardItem);

  /** What the view asks of the page. */
  const page = {
    writes: () => clipboard() !== undefined,
    // The write begins here, in the turn of the key or the tap that ran the
    // command. Nothing is asked for where there is no write, nor while the
    // connection is lost.
    copies(session: string | null) {
      const write = clipboard();
      if (session !== null && write && !thrown()) {
        (link as Link).copies.copies(session, write);
      }
    },
    marked: () => parts.marked,
    gives: (text: string) => gives(text, clipboard(), (says) => parts.said.say(says)),
    thrown,
    composer,
    recent,
    drives: () => link?.loss.there === true && link.showing.drives,
    takes: (text: string) => !thrown() && (link as Link).pasting.takes(text),
    // It goes the way of every paste.
    inserts: (text: string) => parts.emulator.pastes(text),
    snapshots: {
      takes: (session: string) => link?.snapshots.takes(session),
      drops: () => link?.snapshots.drops(),
    },
    tells: (text: string) => parts.said.say(text),
    choose(session: string) {
      const asked = !thrown();
      if (asked) {
        link?.requests.make("session_select", { session });
      }
      return asked;
    },
    jump: () => (link as Link).requests.make("attention_jump", {}),
    take: (session: string) => (link as Link).requests.make("session_take_control", { session }),
    // Not while the connection is lost, nor later: it goes nowhere then.
    acknowledge: (session: string) => void (link as Link).requests.make("session_acknowledge", { session }),
    remove: (session: string, offer: string) =>
      (link as Link).requests.make("session_delete", { session, offer }),
    annotating,
    rebinds: ([type, fields]: Change) => (link as Link).requests.make(type, fields),
    links: (type: string, fields: Record<string, string | null>) => (link as Link).requests.make(type, fields),
    unpair() {
      told.pairing = false;
      if (!thrown()) {
        asks.ask("pairing_cancel", {});
      }
    },
    says: (text: string) => parts.said.say(text),
    unsays: (texts: string[]) => parts.said.unsay(texts),
    announces: (text: string) => parts.announced.says(text),
    types: (keys: string) => parts.emulator.types(keys),
    breaks: () => parts.emulator.breaks(),
    presses: (press: KeyboardEvent) => parts.emulator.presses(press),
    passes: (press: KeyboardEvent) => (parts.emulator.terminal.textarea as HTMLTextAreaElement).dispatchEvent(new KeyboardEvent(press.type, press)),
    focus: () => parts.emulator.terminal.focus(),
    presents: says,
    sizes(pixels: number) {
      // Every drawing of the view says it.
      if (parts.emulator.terminal.options.fontSize !== pixels) {
        parts.pane.sizes(pixels);
        parts.screen.measures();
      }
    },
    exposes(now: Choices["now"], told: Told, waits: boolean) {
      parts.following.follows(told, waits);
      parts.contrast.turns(now.minimum_contrast);
      parts.reader.draw(now, told);
      parts.bell.turns(now.bell);
    },
    holds: (held: boolean) => (held ? parts.settled.hold() : parts.settled.release()),
  };

  /** Shows the web view for the first time, so that it never moves on the way. */
  const show = (preferences: Preferences, setup: Setup) => {
    const choices = new Choices(preferences, (change) => {
      // Only a mode that is chosen here is news to who is here.
      if (change.name === "key_mode") {
        parts.announced.says(`${MODES[change.value as Preferences["key_mode"]]} mode`);
      }
      return (link as Link).requests.make("preference_set", change);
    });
    const layout = new Layout(choices);
    shown = { view: new View(layout, choices, page, told, setup), layout, choices, setup };
    resumes = true;
    const { emulator, settled } = parts;
    parts.screen = opened(
      element("terminal"),
      emulator,
      (fitted) => settled.changed(fitted),
      () => shown?.view.ready(),
    );
  };

  /** Shows another connection's `preferences` and state in the web view that is there. */
  const renew = (preferences: Preferences, setup: Setup) => {
    const { layout, choices } = shown as NonNullable<typeof shown>;
    choices.renews(preferences);
    // The web monitor started again with other settings. What rests on
    // them is made anew, and no panel stays open.
    if (JSON.stringify(setup) !== JSON.stringify(shown?.setup)) {
      shown?.view.close();
      shown = { view: new View(layout, choices, page, told, setup), layout, choices, setup };
    } else {
      shown?.view.renewed();
    }
  };

  /** The web monitor told what the web view shows. */
  const selects = ({ news, showing }: Link) => {
    const { selection } = news;
    if (selection) {
      session = selection.session ?? session;
      parts.emulator.reading.omits(selection.older_omitted);
      showing.told(selection);
      parts.pane.told(selection);
      parts.history.told(selection);
    }
  };

  /** Takes the session for a user who came to the page, if somebody else has it. */
  const comes = () => {
    if (link?.loss.there && arrival.takes(told.selection)) {
      shown?.view.takes();
    }
  };

  /** Shows how the pairing stands that `link` told of, if it told of one: it may be approved and cancelled again. */
  const invites = ({ pairing }: Link) => {
    if (pairing !== undefined) {
      parts.dialog.loses(false);
      parts.dialog.tells(pairing);
    }
  };

  /** `link` has told its state, with `preferences`: it is there, and the view shows it. */
  const arrives = (link: Link, preferences: Preferences) => {
    link.loss.arrives();
    if (told.lost) {
      // The picture is another connection's, whose session may be shown
      // elsewhere by now. A `show` of this connection took its place.
      if (!link.showing.began) {
        parts.emulator.blank();
      }
      parts.pane.reads(undefined);
      told.lost = false;
      parts.announced.says("Reconnected");
    }
    // No toast of the connection before is shown on this one.
    parts.toasts.clear();
    outage.over();
    Object.assign(told, link.news);
    selects(link);
    // The web monitor tells the paired browsers and the pairing after the
    // preferences. Until it has, the list is the last that was told, and
    // the dialog of a pairing asks for nothing.
    parts.browsers.loses(false);
    parts.passkeys.loses(false);
    parts.passkeys.lists(link.passkeys);
    parts.notifications.offers(link.setup);
    parts.notifications.loses(false);
    if (link.browsers) {
      parts.browsers.lists(link.browsers);
      parts.notifications.lists(link.browsers, link.setup);
    }
    invites(link);
    if (shown) {
      renew(preferences, link.setup);
    } else {
      show(preferences, link.setup);
    }
    parts.first.begins(Math.max(0, LOADED - performance.now()));
    // After the view: what had the keyboard in the bar gave it back.
    bar.clear();
    violations.connected(link.send);
    comes();
  };

  /** Tells the user what could not be done, if something could not. */
  const undone = (text: string | undefined) => {
    if (text !== undefined) {
      parts.said.say(text);
    }
  };

  /** `link` was told `message`. */
  const hears = (link: Link, message: Message) => {
    const { news } = link;
    switch (message.type) {
      case "setup":
        link.setup = message;
        return;
      case "sessions":
        link.rows.take(message);
        news.rows = link.rows.listed();
        break;
      case "relays":
        news.relays = message.rows;
        news.unfollowed = message.notice;
        break;
      case "bindings":
        news.bindings = message;
        break;
      case "availability":
        news.unavailable = new Map(message.commands.map(({ id, reason }) => [id, reason]));
        break;
      case "monitor":
        news.starting = message.starting;
        news.incomplete = message.discovery_error;
        news.attention = message.attention;
        break;
      case "selection":
        news.selection = message;
        if (link.loss.there) {
          told.selection = message;
          selects(link);
          shown?.view.selected();
          comes();
        }
        break;
      case "show":
        link.showing.told(message);
        return;
      case "part_ack":
        link.pasting.acknowledged(message);
        return;
      case "part":
        // A snapshot's has rows, and a clipboard copy's has text.
        if ("rows" in message) {
          link.snapshots.came(message);
        } else {
          link.copies.came(message);
        }
        return;
      case "input_discarded":
        parts.said.say("Some input was not sent: the session could not take it");
        return;
      case "result":
        link.pasting.answered(message);
        link.snapshots.answered(message);
        link.copies.answered(message);
        // A choice that was not saved is told in a toast.
        shown?.choices.answered(message);
        undone(shown?.view.answered(message));
        undone(link.answers.answered(message));
        if (link.loss.there) {
          parts.passkeys.answered(message);
          parts.notifications.answered(message);
        }
        break;
      case "browsers":
        link.browsers = message.browsers;
        link.passkeys = message.passkeys;
        if (link.loss.there) {
          parts.browsers.lists(message.browsers);
          parts.passkeys.lists(message.passkeys);
          parts.notifications.lists(message.browsers, link.setup);
        }
        return;
      case "pairing":
        link.pairing = message.pairing;
        news.pairing = message.pairing !== null;
        if (link.loss.there) {
          invites(link);
        }
        break;
      case "toast":
        // None comes before the web view is there: it is for one that shows.
        if (link.loss.there) {
          parts.first.tells(message.toast);
        }
        return;
      case "bell":
        if (link.loss.there && parts.toasts.rings(message.toast)) {
          parts.bell.rings();
        }
        return;
      case "notice":
        parts.said.say(message.text);
        return;
      case "preferences":
        if (link.loss.there) {
          shown?.choices.tells(message);
        } else {
          arrives(link, message);
        }
        break;
      default:
        return;
    }
    if (link.loss.there) {
      Object.assign(told, news);
      shown?.view.draw();
      says();
    }
  };

  /**
   * `ended` is over, closed with `code` if with any: what the page shows
   * stays, to be read, until the page is emptied. A page that was told
   * nothing for ten minutes by now is emptied at once.
   */
  const lost = (ended: Link, code: number | undefined) => {
    violations.lost();
    ended.over = true;
    const heard = ended.loss.lose();
    ended.snapshots.loses();
    ended.copies.loses();
    told.lost = true;
    // The session is read and not typed into: the terminal takes nothing,
    // and its keys are those of a history.
    parts.emulator.freeze(true);
    parts.pane.reads((key) => {
      if (typed(key)) {
        flashes();
      }
    });
    parts.browsers.loses(true);
    parts.passkeys.loses(true);
    parts.notifications.loses(true);
    parts.dialog.loses(true);
    shown?.view.draw();
    bar.show(outage.ends(code, heard));
    parts.toasts.loses();
    parts.toasts.places();
    if (!shown && link === ended) {
      // Nothing of it is shown: what it told is not kept.
      link = undefined;
    }
  };

  /** Empties the page of the web view: see `WebView.empty`. */
  const empty = () => {
    discards();
    shown = undefined;
    size = null;
    Object.assign(told, {
      rows: undefined,
      selection: undefined,
      back: false,
      starting: null,
      incomplete: null,
      attention: 0,
      small: false,
      pairing: false,
      relays: [],
      unfollowed: false,
      bindings: undefined,
      unavailable: new Map(),
    });
    if (link?.over) {
      // It told all that it ever will, and nothing of that is kept.
      link = undefined;
    } else if (link) {
      // One that is on its way shows what it tells in a web view that is
      // made anew, with no dialog of a pairing that it did not tell of.
      link.news.pairing = false;
    }
    parts = made();
  };

  const closed = new AbortController();
  const { signal } = closed;
  element("terminal").addEventListener("paste", thrown, { capture: true, signal });
  hearsActs(document, () => link?.acts, signal);
  hearsBell(document, () => parts.bell, signal);
  document.addEventListener("mouseup", () => parts.marked.looks(), { signal });
  document.addEventListener(
    "visibilitychange",
    () => {
      arrival.seen(visible());
      says();
      comes();
    },
    { signal },
  );
  window.addEventListener("focus", says, { signal });
  window.addEventListener("blur", says, { signal });
  // Where the keyboard is in the page. One that leaves a place for another is
  // told of by the place it comes to: in between it is nowhere.
  document.addEventListener("focusin", says, { signal });
  document.addEventListener(
    "focusout",
    ({ relatedTarget }) => {
      if (!relatedTarget) {
        says();
      }
    },
    { signal },
  );

  return {
    begins(wire, asked) {
      const first = report();
      const next = linked(wire, first);
      link = next;
      return begin(wire, hello(first, id, resumes ? { session } : undefined, asked, tapped()), {
        heard() {
          next.loss.heard();
          arrival.hears(next.news.selection);
        },
        quiet: () => next.loss.quiet,
        told: (message) => hears(next, message),
        bytes: (data) => next.showing.bytes(data),
        lost(code) {
          // A page that was signed out as the connection ended has
          // nothing left to be read, and shows nothing stale.
          if (!signal.aborted) {
            lost(next, code);
          }
        },
      });
    },
    empty,
    session: () => session,
    // The composer calls its field so (index.html).
    held: () => [...composer.held.map((text) => ({ name: "Text to insert", text })), ...annotating.held],
    close() {
      closed.abort();
      violations.lost();
      link?.loss.lose();
      link?.snapshots.loses();
      link?.copies.loses();
      composer.forgets();
      annotating.forgets();
      discards();
    },
  };
}
