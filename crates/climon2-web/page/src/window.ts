// What the browser says of the window that the page is in: its size, whether
// it can be seen, and what an on-screen keyboard leaves of it (uncovered.ts).
import { uncovered } from "./uncovered";

/** What the page does as its window changes. */
export type Changes = {
  /** The window or the device may ask for another layout. */
  arranges(): void;
  /** The window has another size. */
  sizes(): void;
  /** The page came to be seen, or is seen no longer. */
  draws(): void;
};

/** Keeps the view above an on-screen keyboard. */
export function fits(): void {
  const { style } = document.getElementById("view") as HTMLElement;
  const whole = document.documentElement.clientHeight;
  const above = window.visualViewport && uncovered(window.visualViewport, whole);
  style.maxHeight = above ? `${above.height}px` : "";
  style.translate = above ? `0 ${above.top}px` : "";
}

/** Has the page do `changes` as the window changes, whose layout rests on `queries`. */
export function hears({ arranges, sizes, draws }: Changes, queries: MediaQueryList[], signal: AbortSignal): void {
  for (const query of queries) {
    query.addEventListener("change", arranges, { signal });
  }
  document.addEventListener("visibilitychange", draws, { signal });
  window.addEventListener("resize", sizes, { signal });
  window.visualViewport?.addEventListener("resize", fits, { signal });
  window.visualViewport?.addEventListener("scroll", fits, { signal });
}
