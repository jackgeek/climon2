// The title of the page, which its browser tab shows (WUI-14; the owner's
// decision on #1455, as the terminal monitor's host title): climon2, and how
// many connected sessions need attention. The web monitor counts them. No text
// of a session is ever in it: a tab, a window list and the browser's history
// show a title to whoever looks.

/** The title while `attention` connected sessions need attention. */
export function title(attention: number): string {
  return attention > 0 ? `🔗 climon2 (${attention})` : "🔗 climon2";
}
