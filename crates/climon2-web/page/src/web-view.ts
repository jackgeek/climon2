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
import type { Bar } from "./bar";
import { BrowsersPanel } from "./browsers-panel";
import type { Bytes } from "./bytes";
import { Choices } from "./choices";
import { type Live, type Wire, begin } from "./connection";
import { Emulator } from "./emulator";
import { HistoryView } from "./history";
import { HistoryPane } from "./history-pane";
import { Layout } from "./layout";
import { Loss, type Outage, typed } from "./loss";
import {
  type Browser,
  type Invited,
  type Message,
  type Preferences,
  type Setup,
  type Size,
  hello,
  pageId,
} from "./messages";
import { PairDialog } from "./pair-dialog";
import { Answers } from "./paired";
import { Pasting } from "./pasting";
import { Reports, reported, room } from "./report";
import { Requests } from "./requests";
import { Rows } from "./rows";
import { Said } from "./said";
import { type Opened, opened } from "./screen";
import { Settled } from "./settled";
import { Showing } from "./showing";
import { type Told, View } from "./view";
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
};

/** Everything of one connection. Nothing of it is ever another's. */
type Link = {
  /** What lets the parts below send, while the connection is there. */
  loss: Loss;
  send: (message: string | Bytes) => void;
  requests: Requests;
  reports: Reports;
  pasting: Pasting;
  showing: Showing;
  rows: Rows;
  /** What it told of the web view so far. */
  news: Pick<Told, "rows" | "selection" | "starting" | "incomplete" | "pairing">;
  setup: Setup;
  /** The requests about the paired browsers and a pairing that wait for their result. Their numbers are this connection's. */
  answers: Answers;
  /** The paired browsers, once it told them, and how a pairing that this browser started stands. */
  browsers: readonly Browser[] | undefined;
  pairing: Invited | null | undefined;
};

/** The web view on the page. */
export type WebView = {
  /** Shows what the web monitor tells on `wire`, on which the page has just answered its challenge. */
  begins(wire: Wire): Live;
  /** Discards everything that the web view shows and holds. */
  close(): void;
};

export function webView({ bar, outage, violations, forgets }: Around): WebView {
  /** The latest connection: the one that is there or on its way, or was lost last. */
  let link: Link | undefined;
  let shown: { view: View; layout: Layout; choices: Choices; setup: Setup } | undefined;
  /**
   * Which page this is, for the web monitor: by it the page has its session
   * back when it connects again, and another tab does not. It is kept in
   * the page's memory alone, and every web view has its own.
   */
  const id = pageId();
  /** The session that the page showed last. */
  let session: string | null = null;
  let size: Size | null = null;
  const told: Told = {
    rows: undefined,
    selection: undefined,
    back: false,
    starting: null,
    incomplete: null,
    lost: false,
    pairing: false,
  };

  /** Whether what the user just did is thrown away, for there is no connection. The bar says so. */
  const thrown = () => {
    if (link?.loss.there) {
      return false;
    }
    bar.flash();
    return true;
  };
  const report = () =>
    reported({
      visible: document.visibilityState === "visible",
      focused: document.hasFocus(),
      // What else comes to lie over the session joins what is said over it.
      presence: shown ? presence({ ...shown.view.between, over: said.shown }) : "covered",
      size,
      scrolled: told.back,
    });
  const says = () => {
    if (link?.loss.there) {
      link.reports.now(report());
    }
  };

  const emulator = new Emulator({
    typed: (kind, input) => link?.showing.typed(kind, input),
    pasted: (text) => link?.showing.pasted(text),
    reads(place) {
      told.back = place.back;
      history.shows(place);
      shown?.view.draw();
      says();
    },
  });
  const pane = new HistoryPane(element("terminal"), emulator);
  const history = new HistoryView(element("terminal"), emulator, pane);
  const said = new Said(element("said"), says);
  const settled = new Settled<Size | null>((fits) => {
    size = fits;
    says();
  });
  let screen: Opened = { measures() {}, close: () => emulator.terminal.dispose() };

  /** A new connection on `wire`, whose `hello` holds `first`. */
  const linked = (wire: Wire, first: ReturnType<typeof report>): Link => {
    const loss = new Loss(() => Date.now());
    const send = loss.sends((message: string | Bytes) => wire.send(message));
    const requests = new Requests(send);
    const pasting = new Pasting(send, () => requests.number(), (text) => said.say(text));
    // A picture of a connection that is lost may still be drawn. It does
    // not have the terminal take input.
    const screen = {
      begin: emulator.begin.bind(emulator),
      draw: emulator.draw.bind(emulator),
      blank: () => emulator.blank(),
      freeze: (frozen: boolean) => loss.there && emulator.freeze(frozen),
    };
    return {
      loss,
      send,
      requests,
      reports: new Reports(first, send),
      pasting,
      showing: new Showing(send, screen, pasting, told.lost),
      rows: new Rows(),
      // The dialog of a pairing stays as it is until this connection says how the pairing stands.
      news: { rows: undefined, selection: undefined, starting: null, incomplete: null, pairing: told.pairing },
      answers: new Answers(),
      browsers: undefined,
      pairing: undefined,
      // The web monitor says it before anything else.
      setup: {
        type: "setup",
        browser: "",
        address: "",
        wide_from_px: 0,
        header_items: null,
        strip_items: null,
        notifications: false,
      },
    };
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
  };
  const browsers = new BrowsersPanel(asks, () => shown?.setup ?? (link as Link).setup);
  const dialog = new PairDialog(asks);

  /** What the view asks of the page. */
  const page = {
    thrown,
    choose(session: string) {
      const asked = !thrown();
      if (asked) {
        link?.requests.make("session_select", { session });
      }
      return asked;
    },
    take: (session: string) => (link as Link).requests.make("session_take_control", { session }),
    // Not while the connection is lost, nor later: it goes nowhere then.
    acknowledge: (session: string) => void (link as Link).requests.make("session_acknowledge", { session }),
    remove: (session: string, offer: string) =>
      (link as Link).requests.make("session_delete", { session, offer }),
    unpair() {
      told.pairing = false;
      if (!thrown()) {
        asks.ask("pairing_cancel", {});
      }
    },
    focus: () => emulator.terminal.focus(),
    presents: says,
    sizes(pixels: number) {
      // Every drawing of the view says it.
      if (emulator.terminal.options.fontSize !== pixels) {
        pane.sizes(pixels);
        screen.measures();
      }
    },
    holds: (held: boolean) => (held ? settled.hold() : settled.release()),
  };

  /** Shows the web view for the first time, so that it never moves on the way. */
  const show = (preferences: Preferences, setup: Setup) => {
    const choices = new Choices(preferences, (change) =>
      (link as Link).requests.make("preference_set", change),
    );
    const layout = new Layout(choices);
    shown = { view: new View(layout, choices, page, told, setup), layout, choices, setup };
    screen = opened(
      element("terminal"),
      emulator,
      (fitted) => settled.changed(room(fitted)),
      () => shown?.view.ready(),
    );
  };

  /** Shows another connection's `preferences` and state in the web view that is there. */
  const renew = (preferences: Preferences, setup: Setup) => {
    const { layout, choices } = shown as NonNullable<typeof shown>;
    choices.renews(preferences);
    layout.told();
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
      emulator.reading.omits(selection.older_omitted);
      showing.told(selection);
      pane.told(selection);
    }
  };

  /** Shows how the pairing stands that `link` told of, if it told of one: it may be approved and cancelled again. */
  const invites = ({ pairing }: Link) => {
    if (pairing !== undefined) {
      dialog.loses(false);
      dialog.tells(pairing);
    }
  };

  /** `link` has told its state, with `preferences`: it is there, and the view shows it. */
  const arrives = (link: Link, preferences: Preferences) => {
    link.loss.arrives();
    if (told.lost) {
      // The picture is another connection's, whose session may be shown
      // elsewhere by now.
      emulator.blank();
      pane.reads(undefined);
      told.lost = false;
    }
    outage.over();
    Object.assign(told, link.news);
    selects(link);
    // The web monitor tells the paired browsers and the pairing after the
    // preferences. Until it has, the list is the last that was told, and
    // the dialog of a pairing asks for nothing.
    browsers.loses(false);
    if (link.browsers) {
      browsers.lists(link.browsers);
    }
    invites(link);
    if (shown) {
      renew(preferences, link.setup);
    } else {
      show(preferences, link.setup);
    }
    // After the view: what had the keyboard in the bar gave it back.
    bar.clear();
    violations.connected(link.send);
  };

  /** Tells the user what could not be done or saved, if something could not. */
  const unsaved = (text: string | undefined) => {
    if (text !== undefined) {
      said.say(text);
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
      case "monitor":
        news.starting = message.starting;
        news.incomplete = message.discovery_error;
        break;
      case "selection":
        news.selection = message;
        if (link.loss.there) {
          told.selection = message;
          selects(link);
          shown?.view.selected();
        }
        break;
      case "show":
        link.showing.told(message);
        return;
      case "part_ack":
        link.pasting.acknowledged(message);
        return;
      case "input_discarded":
        said.say("Some input was not sent: the session could not take it");
        return;
      case "result":
        link.pasting.answered(message);
        unsaved(shown?.choices.answered(message));
        unsaved(shown?.view.answered(message));
        unsaved(link.answers.answered(message));
        break;
      case "browsers":
        link.browsers = message.browsers;
        if (link.loss.there) {
          browsers.lists(message.browsers);
        }
        return;
      case "pairing":
        link.pairing = message.pairing;
        news.pairing = message.pairing !== null;
        if (link.loss.there) {
          invites(link);
        }
        break;
      case "notice":
        said.say(message.text);
        return;
      case "preferences":
        if (link.loss.there) {
          shown?.choices.tells(message);
          shown?.layout.told();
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

  /** `link` is over, closed with `code` if with any: what the page shows stays, to be read. */
  const lost = (link: Link, code: number | undefined) => {
    violations.lost();
    const heard = link.loss.lose();
    told.lost = true;
    // The session is read and not typed into: the terminal takes nothing,
    // and its keys are those of a history.
    emulator.freeze(true);
    pane.reads((key) => {
      if (typed(key)) {
        bar.flash();
      }
    });
    bar.show(outage.ends(code, heard));
    browsers.loses(true);
    dialog.loses(true);
    shown?.view.draw();
  };

  const closed = new AbortController();
  const { signal } = closed;
  element("terminal").addEventListener("paste", thrown, { capture: true, signal });
  document.addEventListener("visibilitychange", says, { signal });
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
    begins(wire) {
      const first = report();
      const next = linked(wire, first);
      link = next;
      return begin(wire, hello(first, id, shown && { session }), {
        heard: () => next.loss.heard(),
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
    close() {
      closed.abort();
      violations.lost();
      link?.loss.lose();
      settled.stop();
      history.close();
      pane.close();
      said.clear();
      screen.close();
      browsers.close();
      dialog.close();
      shown?.view.close();
    },
  };
}
