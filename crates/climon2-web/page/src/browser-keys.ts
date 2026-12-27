// What browsers do with keys: which of their functions a key of a command
// takes the place of while the page has the keyboard, and which keys they
// never pass on to a page. No page can ask a browser for either, so both are
// from the browsers' own documentation and source, and a user may have given
// the browser other keys. On a Mac a browser has its functions on the command key,
// which is no command's here.

/** What a browser that is on no Mac does with a key, by the library's name of the key. */
const FUNCTIONS: Record<string, string | undefined> = {
  "Ctrl+5": "Go to tab 5",
  "Ctrl+6": "Go to tab 6",
  "Ctrl+7": "Go to tab 7",
  "Ctrl+A": "Select all",
  "Ctrl+B": "Bookmarks",
  "Ctrl+D": "Bookmark this page",
  "Ctrl+E": "Search the web",
  "Ctrl+F": "Find in page",
  "Ctrl+G": "Find next",
  "Ctrl+H": "History",
  "Ctrl+J": "Downloads",
  "Ctrl+K": "Search the web",
  "Ctrl+L": "Go to the address bar",
  "Ctrl+O": "Open file",
  "Ctrl+P": "Print",
  "Ctrl+R": "Reload",
  "Ctrl+S": "Save page",
  "Ctrl+U": "View source",
  "Ctrl+V": "Paste",
  "Ctrl+X": "Cut",
  "Ctrl+Y": "Redo",
  "Ctrl+Z": "Undo",
  "Ctrl+Shift+B": "Bookmarks bar",
  "Ctrl+Shift+C": "Inspect element",
  "Ctrl+Shift+G": "Find previous",
  "Ctrl+Shift+I": "Developer tools",
  "Ctrl+Shift+J": "Console",
  "Ctrl+Shift+R": "Reload without the cache",
  "Ctrl+Shift+S": "Screenshot",
  "Ctrl+Shift+V": "Paste as plain text",
  "Ctrl+Shift+Z": "Redo",
  "Alt+D": "Go to the address bar",
  "Alt+Home": "Home page",
  "Alt+Left": "Back",
  "Alt+Right": "Forward",
};

/** The function of the browser that a command with `key` takes the place of, on a `mac` or elsewhere, if there is one. */
export function replaced(key: string, mac: boolean): string | undefined {
  return mac ? undefined : FUNCTIONS[key];
}

/** What the user is told of the keys that never reach the page, on a `mac` or elsewhere. */
export function keeps(mac: boolean): string {
  return mac
    ? "A browser tab keeps for itself Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp, Ctrl+PageDown and every key with Command. macOS may keep Ctrl with an arrow key."
    : "A browser tab keeps for itself Ctrl+N, Ctrl+T and Ctrl+W, each with Shift too, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+PageUp and Ctrl+PageDown. Firefox also keeps Ctrl+Shift+P, and Ctrl+Q or Ctrl+Shift+Q.";
}
