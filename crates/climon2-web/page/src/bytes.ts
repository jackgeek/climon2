// Bytes as the web view protocol writes them inside JSON: base64url text
// without padding (docs/for-humans/protocol/web-view/sign-in.md, Encodings).

/** Bytes that a browser's own functions take. */
export type Bytes = Uint8Array<ArrayBuffer>;

/** `parts`, one after the other. */
export function joined(...parts: Uint8Array[]): Bytes {
  return Uint8Array.from(parts.flatMap((part) => Array.from(part)));
}

/** `bytes` as base64url text without padding. */
export function base64url(bytes: Uint8Array): string {
  const text = btoa(String.fromCharCode(...bytes));
  return text.replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

/** The bytes that `text` writes. It throws when `text` is not base64url without padding. */
export function unbase64url(text: string): Bytes {
  if (!/^[A-Za-z0-9_-]*$/.test(text)) {
    throw new Error("not base64url");
  }
  const binary = atob(text.replaceAll("-", "+").replaceAll("_", "/"));
  return Uint8Array.from(binary, (one) => one.charCodeAt(0));
}
