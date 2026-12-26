/** Let a desktop visitor slide the preview's key row like a finger would. */
export function mouseSwipe(row: HTMLElement) {
  row.addEventListener("pointerdown", event => {
    if (event.pointerType !== "mouse" || event.button !== 0 || !event.isPrimary) return;
    const { pointerId, clientX } = event;
    const start = row.scrollLeft;
    const gesture = new AbortController();
    const options = { signal: gesture.signal };
    const end = (next: PointerEvent) => {
      if (next.pointerId === pointerId) gesture.abort();
    };
    window.addEventListener("pointerup", end, options);
    window.addEventListener("pointercancel", end, options);
    window.addEventListener("blur", () => gesture.abort(), options);
    window.addEventListener("pointermove", next => {
      if (next.pointerId !== pointerId) return;
      if (!(next.buttons & 1)) return gesture.abort();
      const distance = clientX - next.clientX;
      if (!row.hasPointerCapture(pointerId)) {
        if (Math.abs(distance) < 6) return;
        // Capture only a swipe: its release targets the row, not the key.
        row.setPointerCapture(pointerId);
      }
      row.scrollLeft = start + distance;
    }, options);
  });
}
