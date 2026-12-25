// A passkey as the page asks a browser for one, and as it hands on what the
// browser returned (web view protocol, Adding a passkey and Pairing with a
// passkey). Each expectation is written from `passkey-begin.md`,
// `passkey-add.md` and `post-passkey.md`.
import { expect, test } from "bun:test";
import { GOOD_FOR, able, creation, made, request, used } from "../src/passkey";
import { bytes } from "./keys";

const BEGUN = {
  challenge: "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
  user: "AQIDBAUGBwgJCgsMDQ4PEA",
  exclude: ["-_8", "AQI"],
};

const buffer = (hex: string) => bytes(hex).buffer;

test("a new passkey is asked for as the protocol has it: ES256 alone, found by the device itself, its user verified, no attestation", () => {
  // The browser is asked to wait for a device no longer than the challenge is good for.
  const { timeout, ...asked } = creation(BEGUN, "Phone", "localhost");
  expect(timeout).toBe(120_000);
  expect(asked).toEqual({
    rp: { name: "climon2", id: "localhost" },
    user: { id: bytes("0102030405060708090a0b0c0d0e0f10"), name: "Phone", displayName: "Phone" },
    challenge: bytes("0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20"),
    pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    excludeCredentials: [
      { type: "public-key", id: bytes("fbff") },
      { type: "public-key", id: bytes("0102") },
    ],
    authenticatorSelection: { residentKey: "required", requireResidentKey: true, userVerification: "required" },
    attestation: "none",
  });
  expect(GOOD_FOR).toBe(120_000);
});

test("what is no base64url text asks for no passkey", () => {
  for (const field of ["challenge", "user"] as const) {
    expect(() => creation({ ...BEGUN, [field]: "a+b" }, "Phone", "localhost")).toThrow();
  }
  expect(() => creation({ ...BEGUN, exclude: ["a/b"] }, "Phone", "localhost")).toThrow();
  expect(() => request("a=", "localhost")).toThrow();
});

test("a passkey is asked for by its challenge and the page's host name, with its user verified, and names no credential", () => {
  const { timeout, ...asked } = request("AQID", "c2.example");
  expect(timeout).toBe(120_000);
  expect(asked).toEqual({ challenge: bytes("010203"), rpId: "c2.example", userVerification: "required" });
});

test("what the browser returned of a new passkey goes on unchanged, as base64url", () => {
  const returned = {
    type: "public-key",
    rawId: buffer("fbff"),
    response: { clientDataJSON: buffer("7b7d"), attestationObject: buffer("a0fb") },
  };
  expect(made(returned)).toEqual({ credential: "-_8", client_data: "e30", attestation: "oPs" });
});

test("what the browser returned of a passkey that was used goes on unchanged, as base64url", () => {
  const returned = {
    type: "public-key",
    rawId: buffer("0102"),
    response: {
      clientDataJSON: buffer("7b7d"),
      authenticatorData: buffer("fbff00"),
      signature: buffer("3000"),
      userHandle: buffer("01"),
    },
  };
  expect(used(returned)).toEqual({
    credential: "AQI",
    client_data: "e30",
    authenticator_data: "-_8A",
    signature: "MAA",
  });
});

test("what is no passkey gives nothing to send", () => {
  const response = { clientDataJSON: buffer("7b7d"), attestationObject: buffer("a0"), authenticatorData: buffer("00"), signature: buffer("30") };
  const whole = { type: "public-key", rawId: buffer("01"), response };
  expect(made(whole)).toBeDefined();
  expect(used(whole)).toBeDefined();
  const others: unknown[] = [
    null,
    undefined,
    "passkey",
    { ...whole, type: "password" },
    { ...whole, rawId: "AQ" },
    { ...whole, response: null },
    { type: "public-key", rawId: buffer("01") },
  ];
  for (const other of others) {
    expect(made(other)).toBeUndefined();
    expect(used(other)).toBeUndefined();
  }
  for (const field of ["clientDataJSON", "attestationObject"] as const) {
    expect(made({ ...whole, response: { ...response, [field]: "e30" } })).toBeUndefined();
    const { [field]: _, ...rest } = response;
    expect(made({ ...whole, response: rest })).toBeUndefined();
  }
  for (const field of ["clientDataJSON", "authenticatorData", "signature"] as const) {
    expect(used({ ...whole, response: { ...response, [field]: [1] } })).toBeUndefined();
    const { [field]: _, ...rest } = response;
    expect(used({ ...whole, response: rest })).toBeUndefined();
  }
});

test("a browser has passkeys when it has both the type and the place to ask for one", () => {
  const credentials = { create() {}, get() {} };
  expect(able({ PublicKeyCredential: () => {}, navigator: { credentials } })).toBe(true);
  expect(able({ navigator: { credentials } })).toBe(false);
  // As Playwright's WebKit is on Linux.
  expect(able({ PublicKeyCredential: () => {}, navigator: {} })).toBe(false);
  expect(able({ PublicKeyCredential: () => {}, navigator: { credentials: null } })).toBe(false);
});
