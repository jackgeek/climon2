// What the browser says of the window that the page is in: its size, whether
// it can be seen, and what an on-screen keyboard leaves of it (uncovered.ts).
import { uncovered, yields } from "./uncovered";

/** What the page does as its window changes. */
export type Changes = {
  /** The window or the device may ask for another layout. */
  arranges(): void;
  /** The window has another size. */
  sizes(): void;
  /** The page came to be seen, or is seen no longer, or a part of it that is fitted to its room came back. */
  draws(): void;
};

/**
 * Keeps the view above an on-screen keyboard, and has the strip give way to
 * the key row where that leaves too little for both (phone.css). Returns
 * whether the strip gives way now and did not before, or the other way round.
 */
export function fits(): boolean {
  const { style, classList } = document.getElementById("view") as HTMLElement;
  const whole = document.documentElement.clientHeight;
  const above = window.visualViewport && uncovered(window.visualViewport, whole);
  style.maxHeight = above ? `${above.height}px` : "";
  style.translate = above ? `0 ${above.top}px` : "";
  // How high each is by itself, with the strip in its place and however low the row is now.
  const gave = classList.contains("low");
  classList.remove("low");
  const strip = (document.getElementById("strip") as HTMLElement).offsetHeight;
  const keys = (document.getElementById("key-row") as HTMLElement).scrollHeight;
  const gives = yields(above, strip, keys);
  classList.toggle("low", gives);
  return gives !== gave;
}

/** Has the page do `changes` as the window changes, whose layout rests on `queries`. */
export function hears({ arranges, sizes, draws }: Changes, queries: MediaQueryList[], signal: AbortSignal): void {
  for (const query of queries) {
    query.addEventListener("change", arranges, { signal });
  }
  document.addEventListener("visibilitychange", draws, { signal });
  window.addEventListener("resize", sizes, { signal });
  const moves = () => {
    // The items of the strip are fitted to its width, which it has only while it shows.
    if (fits()) {
      draws();
    }
  };
  window.visualViewport?.addEventListener("resize", moves, { signal });
  window.visualViewport?.addEventListener("scroll", moves, { signal });
}
