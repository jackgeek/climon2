import { expect, test } from "bun:test";
import { base64url, unbase64url } from "../src/bytes";
import { checkNumber, credential, made, signIn, signInBytes } from "../src/credential";
import { BASE_POINT, DOUBLED, bytes, known } from "./keys";

const P256 = { name: "ECDSA", namedCurve: "P-256" };

/** The public key that the bytes `raw` write, to check a signature with. */
function verifier(raw: Uint8Array<ArrayBuffer>): Promise<CryptoKey> {
  return crypto.subtle.importKey("raw", raw, P256, true, ["verify"]);
}

// The numbers of the web monitor's own tests, worked out apart from both.
test("the check number is that of the key, in two groups of three", async () => {
  expect(await checkNumber(BASE_POINT)).toBe("249 807");
  expect(await checkNumber(DOUBLED)).toBe("274 578");
});

test("a check number below 100,000 keeps its leading zeros", async () => {
  const numbers = await Promise.all(
    Array.from({ length: 300 }, (_, seed) => checkNumber(Uint8Array.of(seed >> 8, seed & 255))),
  );
  const short = numbers.filter((number) => number.startsWith("0"));
  expect(short.length).toBeGreaterThan(0);
  expect(numbers.every((number) => /^\d{3} \d{3}$/.test(number))).toBe(true);
});

test("what is signed names the use, the nonce, the key and the address", () => {
  const signed = signInBytes(bytes("aabb"), bytes("04cc"), "http://localhost:7280");
  const text = (value: string) => Array.from(new TextEncoder().encode(value));
  expect(Array.from(signed)).toEqual([
    ...text("climon2 web sign-in"),
    0,
    0xaa,
    0xbb,
    0x04,
    0xcc,
    ...text("http://localhost:7280"),
  ]);
});

test("a key that is made signs, and cannot be exported", async () => {
  const one = await made();
  const { privateKey, publicKey } = one.pair;
  expect(privateKey.algorithm).toEqual(P256);
  expect(privateKey.extractable).toBe(false);
  expect(privateKey.usages).toEqual(["sign"]);
  for (const format of ["pkcs8", "jwk"] as const) {
    expect(crypto.subtle.exportKey(format, privateKey)).rejects.toThrow();
  }
  expect(one.publicKey.length).toBe(65);
  expect(one.publicKey[0]).toBe(4);
  expect(new Uint8Array(await crypto.subtle.exportKey("raw", publicKey))).toEqual(one.publicKey);
  expect((await made()).publicKey).not.toEqual(one.publicKey);
});

test("a kept key pair is the credential it was", async () => {
  const one = await made();
  expect(await credential(one.pair)).toEqual(one);
});

test("the answer to a challenge is the key and its signature of the bytes to sign", async () => {
  const one = await made();
  const nonce = crypto.getRandomValues(new Uint8Array(32));
  const address = "http://localhost:7280";
  const answer = JSON.parse(await signIn(one, nonce, address));
  expect(Object.keys(answer)).toEqual(["type", "key", "signature"]);
  expect(answer.type).toBe("sign_in");
  expect(answer.key).toBe(base64url(one.publicKey));
  const signature = unbase64url(answer.signature);
  // 64 bytes, `r` then `s`.
  expect(signature.length).toBe(64);
  const checks = (signed: Uint8Array<ArrayBuffer>) =>
    verifier(one.publicKey).then((key) =>
      crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, key, signature, signed),
    );
  expect(await checks(signInBytes(nonce, one.publicKey, address))).toBe(true);
  expect(await checks(signInBytes(nonce, one.publicKey, "http://localhost:7281"))).toBe(false);
});

test("a known key is a credential with that key", () => {
  expect(known(BASE_POINT).publicKey).toBe(BASE_POINT);
});
