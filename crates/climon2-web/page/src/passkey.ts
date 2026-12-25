// A passkey, as the page asks the browser for one and as it hands on what
// the browser returned (web view protocol, Adding a passkey and Pairing
// with a passkey). The page makes no passkey and reads none: the browser
// and the user's device do, and what they return goes to the web monitor
// byte for byte, which checks all of it.
//
// A passkey is made for the host name of the address the page was loaded
// from, and the browser offers it at no other. The device is asked to
// verify its user each time. Whether it did is the web monitor's to judge.
import { type Bytes, base64url, unbase64url } from "./bytes";

/** How long a challenge is good for, in ms: the browser is asked to wait for a passkey no longer. */
export const GOOD_FOR = 120_000;

/** What the web monitor gives to make a passkey with, each as base64url text. */
export type Begun = {
  challenge: string;
  /** The value a device knows the user by. */
  user: string;
  /** The credential IDs of the passkeys there are already. */
  exclude: readonly string[];
};

/** What the page is to a browser's passkeys. */
type Has = { PublicKeyCredential?: unknown; navigator: { credentials?: unknown } };

/** Whether `browser` has passkeys at all: the type, and the place to ask for one. */
export function able({ PublicKeyCredential, navigator }: Has): boolean {
  return typeof PublicKeyCredential === "function" && Boolean(navigator.credentials);
}

/**
 * What the page asks the browser for, to have a device make the passkey
 * that the user calls `name`, for the page at `host`. It throws when
 * `begun` is not as the protocol writes it.
 */
export function creation(begun: Begun, name: string, host: string): PublicKeyCredentialCreationOptions {
  return {
    rp: { name: "climon2", id: host },
    user: { id: unbase64url(begun.user), name, displayName: name },
    challenge: unbase64url(begun.challenge),
    pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    excludeCredentials: begun.exclude.map((id) => ({ type: "public-key", id: unbase64url(id) })),
    authenticatorSelection: { residentKey: "required", requireResidentKey: true, userVerification: "required" },
    attestation: "none",
    timeout: GOOD_FOR,
  };
}

/**
 * What the page asks the browser for, to have a passkey of the page at
 * `host` used for `challenge`. It names no passkey: the device offers
 * those it holds for that host. It throws when `challenge` is not as the
 * protocol writes it.
 */
export function request(challenge: string, host: string): PublicKeyCredentialRequestOptions {
  return { challenge: unbase64url(challenge), rpId: host, userVerification: "required", timeout: GOOD_FOR };
}

/** The parts of `returned` that are named in `names`, as base64url text, if it is a passkey that has them all as bytes. */
function parts<Name extends string>(returned: unknown, names: Record<Name, string>): Record<Name | "credential", string> | undefined {
  const { type, rawId, response } = (returned ?? {}) as Record<string, unknown>;
  const held = (response ?? {}) as Record<string, unknown>;
  const all = [rawId, ...Object.values<string>(names).map((name) => held[name])];
  if (type !== "public-key" || !all.every((part) => part instanceof ArrayBuffer)) {
    return undefined;
  }
  const [credential, ...rest] = all.map((part) => base64url(new Uint8Array(part as ArrayBuffer) as Bytes));
  const fields = Object.keys(names).map((field, at) => [field, rest[at]]);
  return { credential, ...Object.fromEntries(fields) };
}

/** The fields of `passkey_add` that `returned` holds, if it is what a browser returns of a new passkey. */
export function made(returned: unknown) {
  return parts(returned, { client_data: "clientDataJSON", attestation: "attestationObject" });
}

/** The fields of `POST /passkey` that `returned` holds, if it is what a browser returns of a passkey that was used. */
export function used(returned: unknown) {
  return parts(returned, {
    client_data: "clientDataJSON",
    authenticator_data: "authenticatorData",
    signature: "signature",
  });
}
