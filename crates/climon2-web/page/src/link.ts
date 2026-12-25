// The pairing code that the link of a QR code carries (web view protocol,
// HTTP paths; resolution #236, item 6): `c2 web pair` draws a QR code of
// the web monitor's public address with the code after a `#`, where no
// request carries it. A page that runs, opened by such a link, takes the code out of
// its address before it does anything else, in place of the address's
// entry in the tab's history, so that the code is in the address bar no
// longer, in no history entry, and comes back with no reload and no step
// back. The code is then entered once, as if it had been typed.
//
// A page that cannot take the code out of its address does not use it: the
// user types the code instead.

/** What begins the part of an address that holds a pairing code. */
const MARK = "#pair=";

/** A pairing code as a link holds it: its 8 characters and nothing else. */
const CODE = /^[0-9A-Za-z]{8}$/;

/** What the browser's address is to the page. */
export type Address = {
  /** The part of the address from its `#` on: empty when it has none. */
  hash: string;
  /** The address without that part and without its origin. */
  path: string;
  /** Puts `path` in place of the address, in the same entry of the tab's history. */
  replace(path: string): void;
};

/**
 * Takes the pairing code out of `address`, when it holds one, and gives
 * it. Null when the address holds none, when what it holds is no pairing
 * code, and when it could not be taken out. An address that holds no
 * pairing code is left as it is.
 */
export function scanned(address: Address): string | null {
  const { hash } = address;
  if (!hash.startsWith(MARK)) {
    return null;
  }
  try {
    address.replace(address.path);
  } catch {
    return null;
  }
  const code = hash.slice(MARK.length);
  return CODE.test(code) ? code : null;
}

/** What an address carried, which is used once: a pairing code, or the number of a notification. */
export class Once<Carried = string> {
  constructor(private code: Carried | null) {}

  /** What it carried, the first time it is asked for. Null from then on, and when there is none. */
  take(): Carried | null {
    const code = this.code;
    this.code = null;
    return code;
  }
}
