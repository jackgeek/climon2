// The height of the note's field in the phone layout: that of its text, so
// that the sheet grows with it (resolution #1138, item 13). The stylesheet
// says how far, and beyond that the text scrolls.
export class NoteHeight {
  /** What the height was last measured for. */
  private measured = "";

  constructor(private readonly note: HTMLTextAreaElement) {}

  /** Has the field be as high as its text, if it `grows`, or as the stylesheet says. */
  draw(grows: boolean): void {
    const { note } = this;
    const now = grows ? `${note.offsetWidth} ${note.value}` : "";
    if (now === this.measured) {
      return;
    }
    this.measured = now;
    // A field that gets lower for a moment takes what it is in along.
    const scrolled = [note, note.closest("#annotations-fields") as Element].map((one) => ({ one, top: one.scrollTop }));
    note.style.height = "0";
    note.style.overflowY = "hidden";
    const height = note.scrollHeight + note.offsetHeight - note.clientHeight;
    note.style.height = grows ? `${height}px` : "";
    note.style.overflowY = "";
    for (const { one, top } of scrolled) {
      one.scrollTop = top;
    }
  }
}
