// Whether what the page shows has room (WACC-09 and WACC-10 of the web
// monitor acceptance documents; resolution #1141, items 35, 37 and 38): how
// large each control is, and what of the page is out of sight with no way
// for its user to bring it there.
import type { Page } from "@playwright/test";
import { CONTROL } from "./contrast";

/** The controls of `page` that a finger or a mouse has less than `least` CSS pixels of, either way, each with its size, and with `hand` what else a mouse shows a hand over. */
export function tiny(page: Page, controls = CONTROL, least = 24, hand = true): Promise<string[]> {
  return page.evaluate(
    ({ controls, least, hand }) => {
      const pressed = [...document.querySelectorAll<HTMLElement>("body *")].filter(
        (one) => one.matches(controls) || (hand && getComputedStyle(one).cursor === "pointer" && getComputedStyle(one.parentElement as Element).cursor !== "pointer"),
      );
      const small = pressed.flatMap((one) => {
        // A panel that has the keyboard itself, and what holds the controls of a list, is none.
        if (one.closest("[inert], .xterm, #load-screen") || !one.checkVisibility({ visibilityProperty: true })) {
          return [];
        }
        const { width, height } = (one.closest("label") ?? one).getBoundingClientRect();
        const name = one.id ? `#${one.id}` : `${one.localName}.${one.className} in #${one.closest("[id]")?.id}`;
        return width > 0 && height > 0 && (width < least || height < least) ? [`${name} ${Math.round(width)}x${Math.round(height)}`] : [];
      });
      return [...new Set(small)];
    },
    { controls, least, hand },
  );
}

/** What `page` has a part of that its user cannot bring into sight: each control and each text that is neither in the window nor in a part that scrolls to it. A text that ends in an ellipsis says so, and is whole elsewhere. */
export function unreachable(page: Page, controls = CONTROL): Promise<string[]> {
  return page.evaluate((controls) => {
    // The pages without a web view scroll as a whole, where they are higher than the window.
    const { clientWidth, scrollHeight, scrollTop } = document.documentElement;
    const texts = [...document.querySelectorAll<HTMLElement>("body *")].filter((one) => [...one.childNodes].some((child) => child instanceof Text && child.data.trim()));
    const cut = [...new Set([...document.querySelectorAll<HTMLElement>(controls), ...texts])].flatMap((one) => {
      if (one.closest("[inert], .xterm, #load-screen, #terminal-ways") || !one.checkVisibility({ visibilityProperty: true })) {
        return [];
      }
      const range = document.createRange();
      range.selectNodeContents(one);
      const box = (one.matches(controls) ? one : range).getBoundingClientRect();
      if (box.width === 0 || box.height === 0) {
        return [];
      }
      let [left, right, top, bottom] = [box.left, box.right, box.top, box.bottom];
      for (let around: HTMLElement | null = one; around && around !== document.body; around = around.parentElement) {
        const { overflowX, overflowY, textOverflow, clipPath, webkitLineClamp, position } = getComputedStyle(around);
        const room = around.getBoundingClientRect();
        if (clipPath !== "none" || textOverflow === "ellipsis" || webkitLineClamp !== "none") {
          // For a screen reader alone, or cut by a mark that says so.
          return [];
        }
        if (["auto", "scroll"].includes(overflowX)) {
          [left, right] = [Math.max(left, room.left), Math.min(right, room.right)];
          if (left > right) {
            [left, right] = [room.left, room.left];
          }
        }
        if (["auto", "scroll"].includes(overflowY)) {
          [top, bottom] = [Math.max(top, room.top), Math.min(bottom, room.bottom)];
          if (top > bottom) {
            [top, bottom] = [room.top, room.top];
          }
        }
        const outside = (["hidden", "clip"].includes(overflowX) && (left < room.left - 1 || right > room.right + 1)) || (["hidden", "clip"].includes(overflowY) && (top < room.top - 1 || bottom > room.bottom + 1));
        if (outside) {
          return [`${one.id || one.className || one.localName} (${one.textContent?.trim().slice(0, 30)}) is cut by ${around.id || around.className}`];
        }
        if (position === "fixed") {
          break;
        }
      }
      const past = left < -1 || top + scrollTop < -1 || right > clientWidth + 1 || bottom + scrollTop > scrollHeight + 1;
      return past ? [`${one.id || one.className || one.localName} (${one.textContent?.trim().slice(0, 30)}) is past the window`] : [];
    });
    return [...new Set(cut)];
  }, controls);
}
