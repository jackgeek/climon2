// Brings what the user does at the terminal to the parts that decide what
// becomes of it: keys and what input methods make to typing.ts, a press of
// the mouse to pointer.ts, and a paste to the web monitor, never to xterm.js.
// It hears each event before xterm.js does, which hears only what is its own.
import type { Emulator } from "./emulator";
import { isMac, presses } from "./pointer";
import { Typing } from "./typing";

/** Listens in `host`, in which the terminal of `emulator` is open. Returns what ends that. */
export function heard(host: HTMLElement, emulator: Emulator): () => void {
  const { terminal } = emulator;
  const field = terminal.textarea as HTMLTextAreaElement;
  // What xterm.js leaves out of what a field asks of the browser.
  field.setAttribute("autocomplete", "off");
  // How to read the session and to leave it (screen-reader.ts).
  field.setAttribute("aria-describedby", "terminal-ways");
  const typing = new Typing(field, (text) => emulator.makes(text), isMac(navigator.platform), () => emulator.awaits);
  const sent = terminal.onKey(() => typing.took());
  const over = new AbortController();
  const first = { capture: true, signal: over.signal };

  host.addEventListener(
    "keydown",
    (event) => {
      if (!typing.pressed(event)) {
        event.stopPropagation();
      }
    },
    first,
  );
  // xterm.js has read the key by now, and leaves its character to the field.
  host.addEventListener(
    "keypress",
    (event) => {
      if (typing.taken) {
        event.preventDefault();
      }
    },
    { signal: over.signal },
  );
  host.addEventListener("beforeinput", ({ inputType }) => typing.begins(inputType), first);

  const own = (type: "input" | "compositionstart" | "compositionupdate" | "compositionend", does: (event: Event) => void) =>
    host.addEventListener(
      type,
      (event) => {
        event.stopPropagation();
        does(event);
      },
      first,
    );
  // The view that xterm.js has for this, over the cursor: the field's place.
  const composed = host.querySelector(".composition-view") as HTMLElement;
  const composes = (composing: boolean) => {
    typing.composes(composing);
    composed.textContent = "";
    composed.classList.toggle("active", composing);
  };
  own("input", () => {
    typing.changed();
    if (!typing.composing) {
      // A key was awaited, and what was composed for it is sent.
      composed.textContent = "";
      composed.classList.remove("active");
    }
  });
  own("compositionstart", () => composes(true));
  own("compositionupdate", (event) => {
    composed.textContent = (event as CompositionEvent).data;
    const { left, top } = field.style;
    const { fontFamily, fontSize } = terminal.options;
    Object.assign(composed.style, { left, top, fontFamily, fontSize: `${fontSize}px` });
  });
  own("compositionend", () => composes(false));

  host.addEventListener(
    "mousedown",
    (press) => presses(press, terminal, navigator.platform),
    first,
  );
  host.addEventListener(
    "paste",
    (event) => {
      event.preventDefault();
      event.stopPropagation();
      emulator.pastes(event.clipboardData?.getData("text/plain") ?? "");
    },
    first,
  );
  return () => {
    over.abort();
    sent.dispose();
  };
}
