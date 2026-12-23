// Known keys for the tests, and stand-ins for what a browser alone has.
import type { Credential } from "../src/credential";

/** The bytes that `hex` writes. */
export function bytes(hex: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(hex.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
}

/** The P-256 base point, uncompressed: a public key whose numbers are known. */
export const BASE_POINT = bytes(
  "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296" +
    "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
);

/** `BASE_POINT` as the page sends it. */
export const BASE_POINT_TEXT =
  "BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU";

/** Twice the base point. */
export const DOUBLED = bytes(
  "047cf27b188d034f7e8a52380304b51ac3c08969e277f21b35a60b48fc47669978" +
    "07775510db8ed040293d9ac69f7430dbba7dade63ce982299e04b79d227873d1",
);

/** A credential with the public key `publicKey` that can sign nothing. */
export function known(publicKey: Uint8Array<ArrayBuffer>): Credential {
  return { pair: {} as CryptoKeyPair, publicKey };
}

/** Lets everything that is due without a timer happen. */
export async function settled(): Promise<void> {
  for (let turn = 0; turn < 50; turn += 1) {
    await Promise.resolve();
  }
}
