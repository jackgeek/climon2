// Draws the pairing page: the boxes that take the pairing code, the check
// number while the browser waits for approval, and what came of a pairing.
// What is typed where, and what the browser then does, is decided in
// code.ts and pairing.ts. The check number is text, and every text is set
// as text.
import { EMPTY, type Entry, erased, typed, whole } from "./code";
import type { Said, State } from "./pairing";

/** What the page says while the browser waits. */
const WAITING = "Waiting for approval";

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
};

/**
 * Makes `section` the pairing page, which gives `enter` each code the user
 * enters. Returns what shows a state of the pairing on it.
 */
export function pairingPage(
  section: HTMLElement,
  enter: (code: string) => void,
): (state: State) => void {
  const find = <E extends HTMLElement>(id: string) => section.querySelector(`#${id}`) as E;
  const entry = find("pairing-entry");
  const check = find("pairing-check");
  const number = find("pairing-number");
  const said = find("pairing-said");
  const button = find<HTMLButtonElement>("pairing-enter");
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

  return (state) => {
    const waiting = state.at === "waiting";
    const entering = state.at === "entering";
    entry.hidden = waiting;
    check.hidden = !waiting;
    number.textContent = waiting ? state.check : "";
    said.textContent = waiting ? WAITING : entering && state.said ? SAID[state.said] : "";
    for (const box of boxes) {
      box.disabled = !entering;
    }
    if (entering) {
      fill({ boxes: [...EMPTY], focus: 0 });
    } else {
      button.disabled = true;
    }
  };
}
