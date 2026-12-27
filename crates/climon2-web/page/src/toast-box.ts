// Draws the toast of the web view (toasts.ts) and finds what it may not
// cover (resolutions #1137, #241 and #1141). It lies over the session, and
// over an open panel, at the top of the page on a phone and at the top right
// of the session otherwise. It never covers a control or a field, a
// confirmation, the lost-connection bar or what a finger is pressed on:
// placing.ts moves it clear of them, or finds no place.
//
// A toast's words are text from a program, perhaps on another machine: they
// are only ever set as the text of an element. The machine is a chip, which
// no text looks like, and comes from the web monitor alone.
//
// It has no Tab stop. The keyboard's ways to a session that needs attention
// are the attention jump and the sessions list. A screen reader is told each
// toast by a line that nobody sees.
import type { Row, Toast } from "./messages";
import { type Box, GAP, spot } from "./placing";
import { type Draws, detailed, texts, tint, urgent } from "./toasts";
import { plain } from "./supplied";

const element = (id: string) => document.getElementById(id) as HTMLElement;

/** The widest a toast is beside the sidebar, in CSS pixels. */
const WIDEST = 420;

/** How much of the page a pressed finger has under it, from its middle to each side. */
const FINGER = 22;

/** Every control and field, but the toast's own and the one by which the terminal takes what is typed. */
const CONTROLS = ":is(button, input, textarea, select, a[href]):not(#toast *, .xterm *)";

/** What is never covered at all: a confirmation, with what it asks, and the lost-connection bar. */
const WHOLE = "#delete-panel, #pair-panel, #lost";

/** What of `one` can be seen: a part that scrolls cuts off what is in it. */
function seen(one: Element): Box {
  let { left, top, right, bottom } = one.getBoundingClientRect();
  for (let at = one.parentElement; at && at.id !== "view"; at = at.parentElement) {
    if (getComputedStyle(at).overflow !== "visible") {
      const around = at.getBoundingClientRect();
      left = Math.max(left, around.left);
      top = Math.max(top, around.top);
      right = Math.min(right, around.right);
      bottom = Math.min(bottom, around.bottom);
    }
  }
  return { left, top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

/** The room in `one`, inside its frame. */
function inner(one: Element): Box {
  const { left, top } = one.getBoundingClientRect();
  return { left: left + one.clientLeft, top: top + one.clientTop, width: one.clientWidth, height: one.clientHeight };
}

export class ToastBox implements Draws {
  private readonly heard = new AbortController();
  /** What of the page may change its size or its place under a toast. */
  private readonly sizes: ResizeObserver;
  /** Where the page is pressed, but for a press on the toast. */
  private pressed: { x: number; y: number } | undefined;
  /** Looks for a place again once the click that ends a press is over. */
  private later: ReturnType<typeof setTimeout> | undefined;

  /**
   * `row` is the row of a session, if the page has it. `on.changed` is
   * called when something may have changed that the toast must be clear of,
   * and the others when the user taps the toast and when they dismiss it.
   */
  constructor(
    private readonly row: (session: string | null) => Row | undefined,
    on: { tapped(): void; dismissed(): void; changed(): void },
  ) {
    const { signal } = this.heard;
    this.sizes = new ResizeObserver(on.changed);
    for (const part of ["view", "terminal", "lost"]) {
      this.sizes.observe(element(part));
    }
    element("toast-go").addEventListener("click", on.tapped, { signal });
    element("toast-dismiss").addEventListener("click", on.dismissed, { signal });
    document.addEventListener("scroll", on.changed, { capture: true, signal });
    document.addEventListener(
      "pointerdown",
      ({ target, clientX, clientY }) => {
        if (!element("toast").contains(target as Node)) {
          this.presses({ x: clientX, y: clientY });
        }
      },
      { capture: true, signal },
    );
    for (const end of ["pointerup", "pointercancel"]) {
      const ends = () => {
        this.presses(undefined);
        // A toast comes or moves after the click that ends the press, not under it.
        clearTimeout(this.later);
        this.later = setTimeout(on.changed);
      };
      document.addEventListener(end, ends, { capture: true, signal });
    }
  }

  shows(toast: Toast): boolean {
    const box = element("toast");
    this.fills(toast);
    const phone = element("view").classList.contains("phone");
    const room = inner(element(phone ? "view" : "terminal"));
    const widest = room.width - 2 * GAP;
    box.style.width = phone ? `${widest}px` : "max-content";
    box.style.maxWidth = `${phone ? widest : Math.min(WIDEST, widest)}px`;
    box.style.left = box.style.top = "0";
    box.hidden = false;
    // Its place is counted from the view's edge while that is moved to be
    // clear of an on-screen keyboard, and from the page's otherwise.
    const { left, top, width, height } = box.getBoundingClientRect();
    const at = spot(room, { width, height }, this.taken());
    if (!at) {
      // One that waits is written nowhere on the page.
      this.hides();
      return false;
    }
    box.style.left = `${at.left - left}px`;
    box.style.top = `${at.top - top}px`;
    return true;
  }

  hides(): void {
    element("toast").hidden = true;
    for (const text of ["machine", "name", "dot", "rest", "detail"]) {
      element(`toast-${text}`).textContent = "";
    }
  }

  says(toast: Toast): void {
    const { kind, machine, text } = toast;
    const said = [machine, text, detailed(toast)].filter(Boolean).join(" ");
    if (urgent(kind)) {
      plain(element("toast-alert"), "toast-heard", said);
    } else {
      plain(element("toast-status"), "toast-heard", said);
    }
  }

  quiet(): void {
    element("toast-alert").textContent = "";
    element("toast-status").textContent = "";
  }

  /** Hears nothing more. */
  close(): void {
    this.heard.abort();
    this.sizes.disconnect();
    clearTimeout(this.later);
    this.presses(undefined);
    this.quiet();
  }

  private fills(toast: Toast): void {
    const { name, colour, rest } = texts(toast, this.row(toast.session));
    element("toast").dataset.kind = toast.kind;
    // A link toast has the colour of the label that its relay's rows show.
    element("toast").style.setProperty("--kind", tint(toast));
    plain(element("toast-machine"), "toast", toast.machine);
    plain(element("toast-name"), "toast", name);
    element("toast-name").style.color = colour;
    element("toast-dot").textContent = name && "•";
    plain(element("toast-rest"), "toast", rest);
    plain(element("toast-detail"), "toast", detailed(toast));
  }

  /** The page is pressed at `at`, or no more. What began beside the toast, such as a drag over the session, goes on under it. */
  private presses(at: { x: number; y: number } | undefined): void {
    this.pressed = at;
    element("toast").classList.toggle("passed", at !== undefined);
  }

  /** What a toast may not cover now. */
  private taken(): Box[] {
    const controls = [...element("view").querySelectorAll(CONTROLS)].filter((one) => !one.closest("[inert]"));
    const boxes = [...controls, ...document.querySelectorAll(WHOLE)].map(seen);
    if (this.pressed) {
      const { x, y } = this.pressed;
      boxes.push({ left: x - FINGER, top: y - FINGER, width: 2 * FINGER, height: 2 * FINGER });
    }
    return boxes.filter(({ width, height }) => width > 0 && height > 0);
  }
}
