// The annotations drawer, and the sheet that it is on a phone: its parts, a page that a test feeds with sessions
// to annotate, and what that page asks to be saved.
import { type Page, expect } from "@playwright/test";
import { PREFERENCES, asked, fed, row, sessions, tell } from "./fed";
import type { WebMonitor } from "./web-monitor";

export const drawer = (page: Page) => page.getByRole("region", { name: "Annotations" });
/** The drawer as the sheet of the phone layout. */
export const sheet = (page: Page) => page.getByRole("dialog", { name: "Annotations" });
/** Either of the two: they are one part of the document. */
const editor = (page: Page) => page.locator("#annotations-drawer");
export const field = (page: Page, name: "Name" | "Note") => editor(page).getByRole("textbox", { name, exact: true });
export const heading = (page: Page) => page.locator("#annotations-label");
export const error = (page: Page) => page.locator("#annotations-says");
/** The mark beside the caption of `name`, which is empty while there is nothing to say. */
export const unsaved = (page: Page, name: "Name" | "Note") => page.locator(`#unsaved-${name.toLowerCase()}`);
export const revert = (page: Page) => editor(page).getByRole("button", { name: "Revert" });

/** The colour picker, its choices in order, and the name that its caption says. */
export const picker = (page: Page) => editor(page).getByRole("listbox", { name: "Colour" });
export const swatch = (page: Page, name: string) => picker(page).getByRole("option", { name, exact: true });
export const colour = (page: Page) => page.locator("#annotations-colour-name");

export const terminal = (page: Page) => page.locator("#terminal textarea");
export const inSidebar = (page: Page, session: string) => page.locator(`#sessions [data-session="${session}"]`);

/** The message that `session` is selected and stands as `view`. */
export const selection = (session: string | null, view = "live", control = "controlling") => ({ type: "selection", session, view, control, message: null, older_omitted: false });

/** The answer to the request `id`. */
export const result = (id: unknown, error: object | null = null) => ({ type: "result", id, error });
export const FAILED = { code: "unavailable", text: "Not connected" };

export const ROWS = ["alpha", "beta", "gamma"].map((session, order) =>
  row(session, { title: `title ${session}`, name: `name ${session}`, note: `note ${session}`, order }),
);

/** Has `page` show `alpha` among three sessions, on a socket of the test's. */
export async function stands(page: Page, web: WebMonitor): Promise<void> {
  await fed(page, web, [PREFERENCES, sessions(ROWS), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await terminal(page).focus();
}

/** Answers the last save, and tells what the session's row says then, as a web monitor does. */
export async function stores(page: Page): Promise<void> {
  const { id, session, ...change } = (await saves(page)).at(-1) as Record<string, unknown>;
  const at = ROWS.find((one) => (one as { session: string }).session === session);
  await tell(page, [result(id), { type: "sessions", rows: [{ ...at, ...change }], gone: [], complete: true }]);
}

/** What a page that a test feeds asked to be saved, in order: each request whole, but for its type. */
export async function saves(page: Page): Promise<Record<string, unknown>[]> {
  return (await asked(page, "annotations_set")).map(({ type: _, ...save }) => save);
}

/** The edge above the drawer, as the mouse finds it. */
export async function top(page: Page): Promise<number> {
  const box = await drawer(page).boundingBox();
  return (box as NonNullable<typeof box>).y;
}

/** Has the window of `page` lose the keyboard to another one, which leaves the field in it as it is, as a browser says so. */
export function leavesWindow(page: Page): Promise<void> {
  return page.evaluate(() => {
    const field = document.activeElement as HTMLElement;
    field.dispatchEvent(new FocusEvent("blur"));
    field.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
    window.dispatchEvent(new Event("blur"));
  });
}
