// What the user types, as the page sends it (web view protocol, Terminal
// bytes): the number of the restoration it was typed on, what kind of input
// it is, and then the input.
import type { Bytes } from "./bytes";

/** Keys, and a report of the mouse, as the protocol numbers them. */
export const KEYS = 0;
export const POINTER = 1;
export type Kind = typeof KEYS | typeof POINTER;

/** How many bytes come before the input: the number, and the kind. */
const HEAD = 5;

/** The binary message for `input` of `kind`, made on the `show` numbered `restoration`. */
export function typed(restoration: number, kind: Kind, input: Uint8Array): Bytes {
  const message = new Uint8Array(HEAD + input.length);
  new DataView(message.buffer).setUint32(0, restoration);
  message[HEAD - 1] = kind;
  message.set(input, HEAD);
  return message;
}
