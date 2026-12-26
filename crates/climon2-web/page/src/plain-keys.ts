// The keys that a part of the page has for itself, such as Escape in the
// annotations drawer: each alone, without a modifier, and not while an input
// method takes it.
import { isTaken } from "./typing";

/** Whether `press` is a key alone. */
function alone(press: KeyboardEvent): boolean {
  const { ctrlKey, altKey, metaKey, shiftKey } = press;
  return !isTaken(press) && ![ctrlKey, altKey, metaKey, shiftKey].includes(true);
}

/** Has `host` hear its keys: what each `does`, by its name. */
export function hearsPlain(host: HTMLElement, does: Readonly<Record<string, ((event: KeyboardEvent) => void) | undefined>>, signal: AbortSignal): void {
  host.addEventListener(
    "keydown",
    (event) => {
      const run = does[event.key];
      if (run && alone(event)) {
        event.preventDefault();
        run(event);
      }
    },
    { signal },
  );
}
