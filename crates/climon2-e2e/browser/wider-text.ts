// The page with wider text than this computer's own system font gives it. A
// user's system font is not the page's to choose, and nothing may leave the
// page's sight by it (#2514).
import type { Page } from "@playwright/test";

/**
 * JetBrains Mono, which the page has with it, so that the text is as wide on
 * every computer. Each letter takes 0.55 of the size. On the page's own words
 * Liberation Sans takes 0.46 and DejaVu Sans 0.52, or 0.5 and 0.59 in bold.
 * What a rule spaces out itself keeps that, and the terminal is left alone.
 */
const WIDER = `
  body *:not(.xterm, .xterm *) { font-family: "JetBrains Mono" !important; }
  * { letter-spacing: -0.05em; }
`;

/** Gives all that `page` loads from now on wider text, by a style sheet that its content policy allows. */
export async function widensText(page: Page): Promise<void> {
  await page.addInitScript((wider) => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(wider);
    document.adoptedStyleSheets = [sheet];
  }, WIDER);
}

/** Waits until the letters of all that `page` shows are there: what is drawn before that has the room of others. */
export function lettered(page: Page): Promise<void> {
  return page.evaluate(async () => {
    // The browser asks for a font once it lays out a text in it.
    document.body.getBoundingClientRect();
    await document.fonts.ready;
  });
}
