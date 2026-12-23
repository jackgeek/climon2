// The browser's credential (ADR 0018): an ECDSA P-256 signing key that the
// browser makes and that no script can export, this page's included. What is
// worked out from it, and what it signs, is byte for byte as
// docs/for-humans/protocol/web-view/sign-in.md has it.
import { type Bytes, base64url, joined } from "./bytes";

/** A key pair and its public key: the 65 bytes of the uncompressed point. */
export type Credential = { readonly pair: CryptoKeyPair; readonly publicKey: Bytes };

const CURVE = { name: "ECDSA", namedCurve: "P-256" };
const SIGNING = { name: "ECDSA", hash: "SHA-256" };

const encoder = new TextEncoder();

/** `label`, a zero byte and `parts`: no two uses of a key or a hash are confused. */
function labelled(label: string, ...parts: Uint8Array[]): Bytes {
  return joined(encoder.encode(label), Uint8Array.of(0), ...parts);
}

/**
 * The check number of `publicKey` as it is shown, such as `041 977`. The
 * user compares it with the one shown where the pairing was started.
 */
export async function checkNumber(publicKey: Uint8Array): Promise<string> {
  const hash = await crypto.subtle.digest(
    "SHA-256",
    labelled("climon2 web check number", publicKey),
  );
  const number = new DataView(hash).getBigUint64(0) % 1_000_000n;
  const digits = number.toString().padStart(6, "0");
  return `${digits.slice(0, 3)} ${digits.slice(3)}`;
}

/**
 * What a browser signs to sign in on one connection: the connection's
 * `nonce`, its own `publicKey` and the `address` its page was loaded from.
 */
export function signInBytes(nonce: Uint8Array, publicKey: Uint8Array, address: string): Bytes {
  return labelled("climon2 web sign-in", nonce, publicKey, encoder.encode(address));
}

/** The credential that `pair` is. */
export async function credential(pair: CryptoKeyPair): Promise<Credential> {
  return { pair, publicKey: new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey)) };
}

/** A new credential. Its private key can sign and cannot be exported. */
export async function made(): Promise<Credential> {
  return credential(await crypto.subtle.generateKey(CURVE, false, ["sign"]));
}

/** The `sign_in` message that answers the challenge `nonce` at `address`. */
export async function signIn(
  { pair, publicKey }: Credential,
  nonce: Uint8Array,
  address: string,
): Promise<string> {
  const signed = signInBytes(nonce, publicKey, address);
  const signature = await crypto.subtle.sign(SIGNING, pair.privateKey, signed);
  return JSON.stringify({
    type: "sign_in",
    key: base64url(publicKey),
    signature: base64url(new Uint8Array(signature)),
  });
}
