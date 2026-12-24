// The page's one script. Where the browser gives it no secure context it
// says so and does nothing else (secure.ts). Anywhere else it first removes
// what another program left in the browser at this address, and where a
// worker of such a program controls the page it reloads, or stops, and
// does nothing else (foreign.ts). A browser that is not paired is then
// shown the pairing page. A paired one signs in and is shown the web view:
// the terminal that draws the session they choose and takes what they type, or
// the take control screen of a session that is shown elsewhere, with the
// user's sessions beside it in the wide layout and in a sheet on a phone. Everything else a
// web view does arrives with later tickets of spec #1300.
//
// From its first line the script keeps what the browser refuses it under the
// content security policy, and reports it on a connection it has signed in
// on, and nowhere else (violations.ts). A page whose stylesheet the browser
// refused does not start: the document goes on saying so.
//
// This file joins the page's parts to the browser: its document, its
// storage, its requests and its sockets. What the page decides is in the
// parts.
import { Bar } from "./bar";
import { BrowsersPanel } from "./browsers-panel";
import type { Bytes } from "./bytes";
import { Choices } from "./choices";
import { type Wire, begin } from "./connection";
import { credential, made } from "./credential";
import { Emulator } from "./emulator";
import { forget, removed, withdrawn } from "./foreign";
import { forgotten } from "./forgetting";
import { Layout } from "./layout";
import { Once, scanned } from "./link";
import { Loss, typed } from "./loss";
import { HistoryView } from "./history";
import { HistoryPane } from "./history-pane";
import { type Preferences, type Setup, type Size, hello } from "./messages";
import { suggested } from "./name";
import { PairDialog } from "./pair-dialog";
import { Answers } from "./paired";
import { Pairing, type Said as Unpaired } from "./pairing";
import { pairingPage } from "./pairing-page";
import { Pasting } from "./pasting";
import { Reports, reported, room } from "./report";
import { Requests } from "./requests";
import { Rows } from "./rows";
import { Said } from "./said";
import { type Opened, opened } from "./screen";
import { secured, styled } from "./secure";
import { Settled } from "./settled";
import { Showing } from "./showing";
import { type Page, enter, start } from "./signin";
import { drop, keep, kept } from "./store";
import { Versions } from "./versions";
import { presence } from "./viewing";
import { type Told, View } from "./view";
import { Violations } from "./violations";

/** What the browser refused the page under its policy, from the script's first line on. */
const violations = new Violations();
document.addEventListener("securitypolicyviolation", (event) => violations.seen(event));

const element = (id: string) => document.getElementById(id) as HTMLElement;
/** Discards the web view that is shown, with everything it holds, if one is. */
let discard = () => {};

/**
 * Shows the web view, and in it what the web monitor tells of on `wire`, on
 * which the page has just answered its challenge: the list of the user's
 * sessions, and the one the user chooses. It is shown once the web monitor
 * has told the user's preferences, so that it never moves on the way.
 * `lost` is called once, when the connection is over. What the page shows
 * then stays under the lost-connection bar, to be read: nothing of this
 * connection is sent from then on, and what the user types, pastes or
 * chooses is thrown away (loss.ts, bar.ts). `forgets` is called when the
 * user has the browser forget its key: it deletes the key and then calls
 * what it is given, which asks the web monitor to revoke this browser.
 */
export function signedIn(
  wire: Wire,
  lost: () => void,
  forgets: (revoke: () => void) => void = () => {},
): void {
  discard();
  element("pairing").hidden = true;

  const loss = new Loss(() => Date.now());
  const bar = new Bar(element("lost"), element("lost-says"), element("lost-at"), element("view"));
  // Everything that this connection's parts send goes through here.
  const send = loss.sends((message: string | Bytes) => wire.send(message));
  /** Whether what the user just did is thrown away, for the connection is lost. The bar says so. */
  const thrown = () => {
    if (loss.lost) {
      bar.flash();
    }
    return loss.lost !== undefined;
  };
  const requests = new Requests(send);
  const told: Told = {
    rows: undefined,
    selection: undefined,
    back: false,
    incomplete: null,
    lost: false,
    pairing: false,
  };
  let size: Size | null = null;
  // Whether the page has let go of everything of this connection.
  let discarded = false;
  // The web monitor says it before anything else.
  let setup: Setup = {
    type: "setup",
    browser: "",
    address: "",
    wide_from_px: 0,
    header_items: null,
    strip_items: null,
    notifications: false,
  };
  let shown: { view: View; layout: Layout; choices: Choices } | undefined;
  const report = () =>
    reported({
      visible: document.visibilityState === "visible",
      focused: document.hasFocus(),
      // What else comes to lie over the session joins what is said over it.
      presence: shown ? presence({ ...shown.view.between, over: said.shown }) : "covered",
      size,
      scrolled: told.back,
    });
  const first = report();
  const reports = new Reports(first, send);
  const says = () => reports.now(report());

  const emulator = new Emulator({
    typed: (kind, input) => showing.typed(kind, input),
    pasted: (text) => showing.pasted(text),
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
  const pasting = new Pasting(send, () => requests.number(), (text) => said.say(text));
  const showing = new Showing(send, emulator, pasting);
  const rows = new Rows();
  const settled = new Settled<Size | null>((fits) => {
    size = fits;
    says();
  });
  /** Tells the user what could not be done or saved, if something could not. */
  const unsaved = (text: string | undefined) => {
    if (text !== undefined) {
      said.say(text);
    }
  };
  let screen: Opened = { measures() {}, close: () => emulator.terminal.dispose() };
  // What the user asks of the paired browsers, and of a pairing of another.
  const answers = new Answers();
  const asks = {
    ask: (type: string, fields: object, done?: string) => answers.awaits(requests.make(type, fields), done),
    forget: () => forgets(() => void requests.make("browser_revoke", { browser: setup.browser })),
  };
  const browsers = new BrowsersPanel(asks, () => setup);
  const dialog = new PairDialog(asks);

  const show = (preferences: Preferences) => {
    const choices = new Choices(preferences, (change) => requests.make("preference_set", change));
    const layout = new Layout(choices);
    const page = {
      thrown,
      choose(session: string) {
        const asked = !thrown();
        if (asked) {
          requests.make("session_select", { session });
        }
        return asked;
      },
      take: (session: string) => requests.make("session_take_control", { session }),
      acknowledge: (session: string) => void requests.make("session_acknowledge", { session }),
      remove: (session: string, offer: string) => requests.make("session_delete", { session, offer }),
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
    shown = { view: new View(layout, choices, page, told, setup), layout, choices };
    screen = opened(
      element("terminal"),
      emulator,
      (fitted) => settled.changed(room(fitted)),
      () => shown?.view.ready(),
    );
  };

  begin(wire, hello(first), {
    heard: () => loss.heard(),
    told(message) {
      switch (message.type) {
        case "setup":
          setup = message;
          return;
        case "sessions":
          rows.take(message);
          told.rows = rows.listed();
          break;
        case "monitor":
          told.incomplete = message.discovery_error;
          break;
        case "selection":
          told.selection = message;
          emulator.reading.omits(message.older_omitted);
          showing.told(message);
          pane.told(message);
          shown?.view.selected();
          break;
        case "show":
          showing.told(message);
          return;
        case "part_ack":
          pasting.acknowledged(message);
          return;
        case "input_discarded":
          said.say("Some input was not sent: the session could not take it");
          return;
        case "result":
          pasting.answered(message);
          unsaved(shown?.choices.answered(message));
          unsaved(answers.answered(message));
          unsaved(shown?.view.answered(message));
          break;
        case "browsers":
          browsers.lists(message.browsers);
          return;
        case "pairing":
          dialog.tells(message.pairing);
          told.pairing = message.pairing !== null;
          break;
        case "notice":
          said.say(message.text);
          return;
        case "preferences":
          if (shown) {
            shown.choices.tells(message);
            shown.layout.told();
          } else {
            show(message);
          }
          break;
        default:
          return;
      }
      shown?.view.draw();
      says();
    },
    bytes: (data) => showing.bytes(data),
    lost(code) {
      violations.lost();
      if (discarded) {
        // The page was signed out as the connection ended: nothing of a
        // session is left to be read, and nothing is shown stale.
        lost();
        return;
      }
      told.lost = true;
      // The session is read and not typed into: the terminal takes nothing,
      // and its keys are those of a history.
      emulator.freeze(true);
      pane.reads((key) => {
        if (typed(key)) {
          bar.flash();
        }
      });
      bar.show(loss.lose(code));
      browsers.loses();
      dialog.loses();
      shown?.view.draw();
      lost();
    },
  });
  // After `hello`, which is the first message of a connection.
  violations.connected(send);

  const heard = new AbortController();
  const { signal } = heard;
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
  discard = () => {
    discarded = true;
    heard.abort();
    settled.stop();
    history.close();
    pane.close();
    said.clear();
    bar.clear();
    browsers.close();
    dialog.close();
    screen.close();
    shown?.view.close();
    discard = () => {};
  };
}

/** Shows that the page is out of date, and a button that loads it again. */
function stop(): void {
  discard();
  element("pairing").hidden = true;
  element("out-of-date").hidden = false;
  element("reload").focus();
}

/** The page as the browser has it. */
function page(): Page {
  // Before anything else of a page that runs: the pairing code that a QR
  // code's link carries leaves the address, and the tab's history with it.
  // A page that refuses to run does not come here, and changes nothing.
  const linked = new Once(
    scanned({
      hash: location.hash,
      path: location.pathname + location.search,
      replace: (path) => history.replaceState(history.state, "", path),
    }),
  );
  const build = document.documentElement.dataset.build;
  const section = element("pairing");
  const reload = () => location.reload();
  element("reload").addEventListener("click", reload);
  const versions = new Versions({ storage: () => sessionStorage, reload, stop });
  let pairing: Pairing;
  // Whether the browser keeps a key that the web monitor refused.
  let held = false;
  // Whether the user had the browser forget its key on the socket that is
  // open: what that socket says from then on is nothing to the page.
  let left = false;
  let forgetting = false;
  /**
   * "Forget this browser": deletes the browser's key and unregisters the
   * notification worker, then has `revoke` ask the web monitor to revoke
   * this browser, where a web view asks, and shows the pairing page. It is
   * the one place that deletes the key.
   */
  const forgets = async (revoke: () => void = () => {}) => {
    if (forgetting) {
      return;
    }
    forgetting = true;
    const said = await forgotten({
      drop: () => drop(indexedDB),
      withdraw: () => withdrawn(location.origin, navigator.serviceWorker),
    });
    revoke();
    pairs(said, said === "undeleted");
    left = true;
    forgetting = false;
  };
  const show = pairingPage(section, (code) => pairing.enter(code), () => void forgets());
  /** Shows the pairing page and nothing else, which says `said`, in a browser that has `kept` a key or has none. */
  const pairs = (said: Unpaired | null, kept: boolean) => {
    // Nothing of a session stays on a page that is not signed in.
    discard();
    held = kept;
    pairing = new Pairing({
      make: made,
      keep: ({ pair }) => keep(indexedDB, pair),
      async post(path, body) {
        const answer = await fetch(`${path}?build=${build}`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
          cache: "no-store",
          credentials: "omit",
        });
        return versions.read(answer);
      },
      name: suggested(navigator.userAgent),
      show: (state) => show(state, held),
      paired: (credential) => enter(own, credential),
    });
    section.hidden = false;
    show({ at: "entering", said }, held);
    const code = linked.take();
    if (code !== null) {
      void pairing.enter(code);
    }
  };
  const own: Page = {
    kept: async () => {
      const pair = await kept(indexedDB);
      return pair && credential(pair);
    },
    connect() {
      left = false;
      return new WebSocket(`${location.origin.replace(/^http/, "ws")}/socket?build=${build}`);
    },
    address: location.origin,
    pair(refused) {
      if (!left) {
        pairs(refused ? "revoked" : null, refused);
      }
    },
    view: (wire) => signedIn(wire, () => {}, (revoke) => void forgets(revoke)),
    match: () => versions.match(),
    differ: () => versions.differ(),
  };
  return own;
}

/** Starts the page, whose stylesheet the browser has taken. */
function open(): void {
  // The document's text for a page that did not start. It stays until the
  // page starts, or says something of its own in its place: a page that
  // stops says nothing but this.
  const text = element("not-started");
  // Nothing of the page is made before this: a page that refuses has read
  // and kept nothing. One that runs starts only when every worker but the
  // web monitor's own is gone, the page cache is empty and no worker
  // controls the page. Under a worker it reloads or stops, and the
  // document goes on saying that climon2 could not start.
  secured({
    secure: globalThis.isSecureContext,
    run: () =>
      void removed({
        address: location.origin,
        workers: navigator.serviceWorker,
        caches: globalThis.caches,
        storage: () => sessionStorage,
      }).then((next) => {
        if (next === "start") {
          const own = page();
          forget(() => sessionStorage);
          text.remove();
          start(own);
        } else if (next === "reload") {
          location.reload();
        }
      }),
    refuse() {
      text.remove();
      element("not-secure").hidden = false;
    },
  });
}

if (document.getElementById("pairing")) {
  styled(document.querySelector<HTMLLinkElement>('link[rel="stylesheet"]'), open);
}
