// A paste, as the page sends it (web view protocol, `paste` and `part`): the
// request that says for which session and picture it is, and then its text.
// The web monitor makes the session's bytes of it, and the monitor library
// brackets them as the program asked.
//
// The text goes in one part. One that does not fit a message is not sent:
// more parts, and the limit of a paste, are
// https://github.com/jackgeek/climon2/issues/1376's.

/** The most bytes of one message (web view protocol, Framing). */
const MESSAGE_MOST = 65_536;

/** What a paste is for: the number of its request, and the picture that the user saw. */
export type Pasted = { id: number; session: string; restoration: number };

/** The messages of a paste of `text`, in order: none when it is too long. */
export function pasting({ id, session, restoration }: Pasted, text: string): string[] {
  // Half a character of the browser's text is no text to anyone else.
  const whole = text.toWellFormed();
  const part = JSON.stringify({ type: "part", id, number: 0, text: whole, last: true });
  if (new TextEncoder().encode(part).length > MESSAGE_MOST) {
    return [];
  }
  return [JSON.stringify({ type: "paste", id, session, restoration }), part];
}
