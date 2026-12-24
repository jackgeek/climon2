// The buttons that show the page in full screen and leave it again (#1934).
// The whole document fills the screen, so everything that the page ever
// shows is in it: a panel, the lost-connection bar and the pairing page too.
//
// Only a press of a button enters it. The browser has ways of its own out of
// it, such as Escape, which the page does not hear of as a key: so the
// buttons say what the browser says, and never what was asked of it.

/** Has each of `buttons` do so in `document` until `signal`. A browser with no full screen for a page has none of them. */
export function fullScreen(document: Document, buttons: HTMLElement[], signal: AbortSignal): void {
  const draw = () => {
    for (const button of buttons) {
      button.hidden = !document.fullscreenEnabled;
      button.setAttribute("aria-pressed", `${Boolean(document.fullscreenElement)}`);
    }
  };
  const press = () => {
    const done = document.fullscreenElement
      ? document.exitFullscreen()
      : document.documentElement.requestFullscreen();
    // A browser that refuses changes nothing, and nothing is said of it.
    done.catch(() => {});
  };
  for (const button of buttons) {
    button.addEventListener("click", press, { signal });
  }
  document.addEventListener("fullscreenchange", draw, { signal });
  draw();
}
