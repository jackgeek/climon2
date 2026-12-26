// Draws the pairing page: the boxes that take the pairing code, the check
// number while the browser waits for approval, and what came of a pairing.
// What is typed where, and what the browser then does, is decided in
// code.ts and pairing.ts. The check number is text, and every text is set
// as text, the name of the browser that started the pairing too. "Forget
// this browser" is offered to a browser that keeps a key which the web
// monitor refused, while it enters no code. "Pair again with a passkey" is
// offered to a browser that has passkeys, while it enters no code either.
import { EMPTY, type Entry, erased, typed, whole } from "./code";
import type { Said, State } from "./pairing";
import { plain, undirected } from "./supplied";

/** What the page says while the browser waits. */
const WAITING = "Waiting for approval";

/** What the page says while the user's device is asked for a passkey. */
const ASKING = "Waiting for your passkey";

/** What the page says of a pairing that did not pair the browser. */
const SAID: Record<Said, string> = {
  refused: "That code was not accepted. Check it, or start a new pairing for a new code.",
  unanswered:
    "The time to approve this browser ran out, and it was not paired. Start a new pairing for a new code.",
  ended: "The pairing ended, and this browser was not paired. Start a new pairing for a new code.",
  failed: "The web monitor did not answer. Try again.",
  unkept: "This browser did not keep its key, so it cannot stay paired.",
  revoked:
    "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.",
  forgotten:
    "This browser has deleted its key and is no longer paired. If it is still listed among the paired browsers, revoke it there.",
  undeleted:
    "This browser could not delete its key. Clear this site's data in the browser's settings to delete it.",
  unused: "No passkey was used, and this browser was not paired. Try again, or type a pairing code.",
  unaccepted:
    "That passkey was not accepted, and this browser was not paired. A passkey pairs a browser only at the address it was added at, and only until it is removed.",
  full: "32 browsers are paired already, and this browser was not paired. Revoke one before you pair another.",
};

/** What the page says of `state`. */
function says(state: State): string {
  switch (state.at) {
    case "waiting":
      return state.by === null ? WAITING : `${WAITING} in ${undirected(state.by)}`;
    case "asking":
      return ASKING;
    case "entering":
      return state.said ? SAID[state.said] : "";
    default:
      return "";
  }
}

/**
 * Makes `section` the pairing page, which gives `enter` each code the user
 * enters, and calls `forget` when the user has the browser forget its key.
 * A browser that has passkeys is given `passkey`, which is called when the
 * user pairs with one. Returns what shows a state of the pairing on it, for
 * a browser that has `kept` a key or has none.
 */
export function pairingPage(
  section: HTMLElement,
  enter: (code: string) => void,
  forget: () => void,
  passkey?: () => void,
): (state: State, kept: boolean) => void {
  const find = <E extends HTMLElement>(id: string) => section.querySelector(`#${id}`) as E;
  const entry = find("pairing-entry");
  const check = find("pairing-check");
  const number = find("pairing-number");
  const said = find("pairing-said");
  const button = find<HTMLButtonElement>("pairing-enter");
  const forgetting = find<HTMLButtonElement>("pairing-forget");
  const again = find<HTMLButtonElement>("pairing-passkey");
  find("pairing-lost").hidden = !passkey;
  again.addEventListener("click", () => passkey?.());
  const boxes = Array.from(section.querySelectorAll<HTMLInputElement>(".box"));
  let held = EMPTY;

  const fill = ({ boxes: filled, focus }: Entry) => {
    held = filled;
    boxes.forEach((box, index) => {
      box.value = held[index];
    });
    button.disabled = whole(held) === null;
    boxes[focus].focus();
  };
  const entered = () => {
    const code = whole(held);
    if (code !== null && !button.disabled) {
      enter(code);
    }
  };
  boxes.forEach((box, index) => {
    box.addEventListener("focus", () => box.select());
    box.addEventListener("input", () => fill(typed(held, index, box.value)));
    box.addEventListener("keydown", (event) => {
      if (event.key === "Backspace" && box.value === "") {
        event.preventDefault();
        fill(erased(held, index));
      } else if (event.key === "Enter") {
        entered();
      }
    });
  });
  button.addEventListener("click", entered);
  forgetting.addEventListener("click", forget);

  return (state, kept) => {
    const waiting = state.at === "waiting";
    const entering = state.at === "entering";
    entry.hidden = waiting;
    check.hidden = !waiting;
    number.textContent = waiting ? state.check : "";
    plain(said, "pairing-page", says(state));
    // Not while a code is on its way: a pairing that completes keeps a new key.
    forgetting.hidden = !(entering && kept);
    for (const box of boxes) {
      box.disabled = !entering;
    }
    if (!entering && document.activeElement === again) {
      // A button that is disabled does not keep the keyboard, which is the boxes' again afterwards.
      again.blur();
    }
    again.disabled = !entering;
    if (entering) {
      fill({ boxes: [...EMPTY], focus: 0 });
    } else {
      button.disabled = true;
    }
  };
}
