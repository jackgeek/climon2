// A passkey device for a page test: nothing here is a real authenticator,
// and no test touches one.
//
// - `virtual` is Chromium's own simulated device, which its debugging
//   protocol offers. The browser's passkey support is the real one: it
//   judges the address, asks the device and writes what the page gets.
//   Firefox and WebKit offer Playwright no such device.
// - `standIn` is a device of the test's own, in the place of the browser's
//   passkey support: it answers the page's two requests with what a
//   browser returns, written here byte by byte from the Web Authentication
//   standard. It shows what the page and the web monitor do with a passkey
//   in every browser, and nothing of that browser's own passkey support.
//
// Each records its private keys as used, so the test's blanket check holds
// that none of them is in a log, in the climon2 home or in the browser's
// storage.
import { type KeyObject, createHash, createPrivateKey, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import type { CDPSession, Page } from "@playwright/test";
import type { Used } from "./blanket";

/** The private number of `key`, in hexadecimal, as the blanket check looks for it. */
function secret(key: KeyObject): string {
  return Buffer.from(key.export({ format: "jwk" }).d as string, "base64url").toString("hex");
}

/** Chromium's simulated device, for the browser of one page. */
export class Virtual {
  private constructor(
    private readonly session: CDPSession,
    private readonly id: string,
    private readonly used: Used,
  ) {}

  /** Gives the browser of `page` a device that holds passkeys itself and `verifies` its user, or does not. */
  static async on(page: Page, used: Used, verifies: boolean): Promise<Virtual> {
    const session = await page.context().newCDPSession(page);
    await session.send("WebAuthn.enable");
    const { authenticatorId } = await session.send("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: verifies,
        automaticPresenceSimulation: true,
      },
    });
    return new Virtual(session, authenticatorId, used);
  }

  /** From now on the device `verifies` its user, or does not. */
  async verifies(verifies: boolean): Promise<void> {
    await this.session.send("WebAuthn.setUserVerified", { authenticatorId: this.id, isUserVerified: verifies });
  }

  /** How many passkeys the device holds. Each one's private key is recorded as used. */
  async holds(): Promise<number> {
    const { credentials } = await this.session.send("WebAuthn.getCredentials", { authenticatorId: this.id });
    for (const { privateKey } of credentials) {
      const key = createPrivateKey({ key: Buffer.from(privateKey, "base64"), format: "der", type: "pkcs8" });
      this.used.key(secret(key));
    }
    return credentials.length;
  }
}

/** What the page asked a device for, as far as a scenario reads it. */
export type Asked = {
  kind: "create" | "get";
  /** The relying party: the host name that the passkey is for. */
  rp: string;
  /** Whether the device must verify its user. */
  verification: string | null;
  /** For a new passkey: the algorithms, whether the device must hold it itself, and the attestation. */
  algorithms: number[] | null;
  resident: string | null;
  attestation: string | null;
  /** How many credentials were excluded, or allowed. */
  named: number;
};

/** What the page's script sends to the device, and what it gets. */
type Request = Asked & { origin: string; challenge: string; exclude: string[] };
type Answer = { error: string } | { id: string; response: Record<string, string> };

declare global {
  /** Asks the test's stand-in device. */
  var passkeyDevice: (request: Request) => Promise<Answer>;
}

const sha256 = (bytes: Buffer | string) => createHash("sha256").update(bytes).digest();

/** The authenticator data's flags: the user was present, was verified, and a new credential follows. */
const PRESENT = 0x01;
const VERIFIED = 0x04;
const ATTESTED = 0x40;

/** A device of the test's own, which answers in the place of the browser's passkey support. */
export class StandIn {
  /** The passkeys it holds: each one's relying party, credential ID and key. */
  private readonly held: { rp: string; id: Buffer; key: KeyObject }[] = [];
  /** Everything the page asked it for, in order. */
  readonly asked: Asked[] = [];

  private constructor(
    private readonly used: Used,
    /** Whether it verifies its user. One that does not still makes and uses passkeys, and says so in them. */
    public verifies: boolean,
  ) {}

  /** Puts a device that `verifies` its user, or does not, in the place of the passkey support of `page`'s browser, from the next page it loads on. */
  static async on(page: Page, used: Used, verifies: boolean): Promise<StandIn> {
    const device = new StandIn(used, verifies);
    await page.exposeFunction("passkeyDevice", (request: Request) => device.answers(request));
    await page.addInitScript(() => {
      const text = (buffer: BufferSource) => btoa(String.fromCharCode(...new Uint8Array(buffer as ArrayBuffer)));
      const bytes = (base64: string) => Uint8Array.from(atob(base64), (one) => one.charCodeAt(0)).buffer;
      const ask = async (kind: "create" | "get", asked: Record<string, never>) => {
        const selection = (asked.authenticatorSelection ?? {}) as Record<string, string>;
        const named = ((kind === "create" ? asked.excludeCredentials : asked.allowCredentials) ?? []) as { id: BufferSource }[];
        const answer = await globalThis.passkeyDevice({
          kind,
          origin: location.origin,
          rp: kind === "create" ? (asked.rp as { id: string }).id : asked.rpId,
          challenge: text(asked.challenge),
          verification: asked.userVerification ?? selection.userVerification ?? null,
          algorithms: (asked.pubKeyCredParams as { alg: number }[] | undefined)?.map(({ alg }) => alg) ?? null,
          resident: selection.residentKey ?? null,
          attestation: asked.attestation ?? null,
          named: named.length,
          exclude: named.map(({ id }) => text(id)),
        });
        if ("error" in answer) {
          throw new DOMException("the test's device made or used no passkey", answer.error);
        }
        const response = Object.entries(answer.response).map(([name, held]) => [name, bytes(held)]);
        return { type: "public-key", rawId: bytes(answer.id), response: Object.fromEntries(response) };
      };
      Object.defineProperty(navigator, "credentials", {
        configurable: true,
        value: {
          create: ({ publicKey }: { publicKey: Record<string, never> }) => ask("create", publicKey),
          get: ({ publicKey }: { publicKey: Record<string, never> }) => ask("get", publicKey),
        },
      });
      // As a browser with passkeys has it.
      (globalThis as { PublicKeyCredential?: unknown }).PublicKeyCredential ??= function PublicKeyCredential() {};
    });
    return device;
  }

  /** How many passkeys it holds. */
  get holds(): number {
    return this.held.length;
  }

  private answers(request: Request): Answer {
    const { origin, challenge, exclude, ...asked } = request;
    this.asked.push(asked);
    const data = (type: string) =>
      Buffer.from(
        JSON.stringify({
          type,
          challenge: Buffer.from(challenge, "base64").toString("base64url"),
          origin,
          crossOrigin: false,
        }),
      );
    return asked.kind === "create" ? this.makes(asked.rp, exclude, data("webauthn.create")) : this.uses(asked.rp, data("webauthn.get"));
  }

  /** The authenticator data up to its counter, with `more` flags. */
  private head(rp: string, more: number): Buffer {
    const flags = PRESENT | (this.verifies ? VERIFIED : 0) | more;
    return Buffer.concat([sha256(rp), Buffer.from([flags, 0, 0, 0, 0])]);
  }

  /** Makes a passkey for `rp`, unless it holds one of `exclude`. */
  private makes(rp: string, exclude: string[], client: Buffer): Answer {
    if (this.held.some(({ id }) => exclude.includes(id.toString("base64")))) {
      return { error: "InvalidStateError" };
    }
    const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
    this.used.key(secret(privateKey));
    const id = randomBytes(16);
    this.held.push({ rp, id, key: privateKey });
    const { x, y } = publicKey.export({ format: "jwk" });
    const point = (text: string | undefined) => Buffer.from(text as string, "base64url");
    // The COSE key: EC2, ES256, P-256, x and y.
    const cose = Buffer.concat([
      Buffer.from([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]),
      point(x),
      Buffer.from([0x22, 0x58, 0x20]),
      point(y),
    ]);
    const data = Buffer.concat([this.head(rp, ATTESTED), Buffer.alloc(16), Buffer.from([0, id.length]), id, cose]);
    // The attestation object: the format `none`, an empty statement, and the authenticator data.
    const attestation = Buffer.concat([
      Buffer.from([0xa3, 0x63]),
      Buffer.from("fmt"),
      Buffer.from([0x64]),
      Buffer.from("none"),
      Buffer.from([0x67]),
      Buffer.from("attStmt"),
      Buffer.from([0xa0, 0x68]),
      Buffer.from("authData"),
      Buffer.from([0x58, data.length]),
      data,
    ]);
    return {
      id: id.toString("base64"),
      response: { clientDataJSON: client.toString("base64"), attestationObject: attestation.toString("base64") },
    };
  }

  /** Uses the passkey it holds for `rp`, the newest if it holds more than one. */
  private uses(rp: string, client: Buffer): Answer {
    const passkey = this.held.findLast((held) => held.rp === rp);
    if (!passkey) {
      return { error: "NotAllowedError" };
    }
    const data = this.head(rp, 0);
    const signature = sign("sha256", Buffer.concat([data, sha256(client)]), passkey.key);
    return {
      id: passkey.id.toString("base64"),
      response: {
        clientDataJSON: client.toString("base64"),
        authenticatorData: data.toString("base64"),
        signature: signature.toString("base64"),
      },
    };
  }
}
