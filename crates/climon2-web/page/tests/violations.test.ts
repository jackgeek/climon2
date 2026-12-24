import { expect, test } from "bun:test";
import { SENT_MOST, WAITING_MOST, Violations, blocked } from "../src/violations";

/** The report of a violation of `directive` by something from `origin`, as it is sent. */
function report(directive: string, origin: string): string {
  return JSON.stringify({ type: "policy_violation", directive, blocked: origin });
}

/** A violation as the browser tells the page of it. */
function violation(effectiveDirective: string, blockedURI: string) {
  return { effectiveDirective, blockedURI, sourceFile: "https://not.sent.example/file.js" };
}

/** A connection that keeps what is sent on it. */
function connection(): { sent: string[]; send: (message: string) => void } {
  const sent: string[] = [];
  return { sent, send: (message) => sent.push(message) };
}

test("of an address only its origin is reported", () => {
  expect(blocked("https://other.example/path/of/it?query=1#part")).toBe("https://other.example");
  expect(blocked("http://localhost:7280/assets/main.js")).toBe("http://localhost:7280");
  expect(blocked("wss://other.example:8443/socket?build=1")).toBe("wss://other.example:8443");
  expect(blocked("https://user:secret@other.example/")).toBe("https://other.example");
  expect(blocked("HTTPS://Other.Example")).toBe("https://other.example");
});

test("of an address with no origin only its scheme is reported", () => {
  expect(blocked("data:text/plain,what it holds")).toBe("data");
  expect(blocked("about:blank")).toBe("about");
  expect(blocked("mailto:someone@other.example")).toBe("mailto");
});

test("a word that the browser gives for what it refused is reported as it is", () => {
  for (const word of ["inline", "eval", "trusted-types-sink", "a", "-"]) {
    expect(blocked(word)).toBe(word);
  }
});

test("anything else is reported as one fixed word, and nothing of it is sent", () => {
  for (const text of ["", "two words", "Inline", "inline1", "in_line", "/a/path", "?", "inline\n", "é"]) {
    expect(blocked(text)).toBe("other");
  }
  // A word only as a whole: not one that begins or ends as a word does.
  expect(blocked("inline two")).toBe("other");
  expect(blocked("1inline")).toBe("other");
});

test("a violation is not reported before the page has signed in, and is then", () => {
  const violations = new Violations();
  violations.seen(violation("img-src", "https://other.example/a"));
  violations.seen(violation("style-src-elem", "inline"));
  const { sent, send } = connection();
  violations.connected(send);
  expect(sent).toEqual([
    report("img-src", "https://other.example"),
    report("style-src-elem", "inline"),
  ]);
  // What waited is reported once.
  const second = connection();
  violations.connected(second.send);
  expect(second.sent).toEqual([]);
  expect(sent).toHaveLength(2);
});

test("a violation of a page that has signed in is reported at once, each time", () => {
  const violations = new Violations();
  const { sent, send } = connection();
  violations.connected(send);
  expect(sent).toEqual([]);
  violations.seen(violation("connect-src", "wss://other.example/socket"));
  violations.seen(violation("connect-src", "wss://other.example/socket"));
  const once = report("connect-src", "wss://other.example");
  expect(sent).toEqual([once, once]);
});

test("a report holds the rule and the origin, and nothing else of the violation", () => {
  const violations = new Violations();
  const { sent, send } = connection();
  violations.connected(send);
  violations.seen({
    ...violation("img-src", "https://other.example/secret"),
    documentURI: "https://here.example/#code",
    sample: "what was written",
  } as never);
  expect(sent).toEqual(['{"type":"policy_violation","directive":"img-src","blocked":"https://other.example"}']);
});

test("a rule's name is cut to 64 characters", () => {
  const violations = new Violations();
  const { sent, send } = connection();
  violations.connected(send);
  violations.seen(violation("a".repeat(64), "inline"));
  violations.seen(violation("b".repeat(65), "inline"));
  violations.seen(violation("", "c".repeat(300)));
  expect(sent).toEqual([
    report("a".repeat(64), "inline"),
    report("b".repeat(64), "inline"),
    report("", "c".repeat(64)),
  ]);
});

test("while the connection is lost a violation waits for the next one", () => {
  const violations = new Violations();
  const first = connection();
  violations.connected(first.send);
  violations.lost();
  violations.seen(violation("img-src", "inline"));
  expect(first.sent).toEqual([]);
  const second = connection();
  violations.connected(second.send);
  expect(second.sent).toEqual([report("img-src", "inline")]);
  violations.seen(violation("font-src", "inline"));
  expect(second.sent).toHaveLength(2);
  expect(first.sent).toEqual([]);
});

test("at most 16 violations wait, and the first ones are kept", () => {
  expect(WAITING_MOST).toBe(16);
  const violations = new Violations();
  for (let number = 0; number < 18; number += 1) {
    violations.seen(violation("img-src", `https://${number}.example`));
  }
  const { sent, send } = connection();
  violations.connected(send);
  const expected = Array.from({ length: 16 }, (_, number) =>
    report("img-src", `https://${number}.example`),
  );
  expect(sent).toEqual(expected);
});

test("at most 64 violations are reported on one connection, and the next has its own", () => {
  expect(SENT_MOST).toBe(64);
  const violations = new Violations();
  // What waited counts too.
  violations.seen(violation("img-src", "inline"));
  const first = connection();
  violations.connected(first.send);
  for (let number = 0; number < 70; number += 1) {
    violations.seen(violation("img-src", "inline"));
  }
  expect(first.sent).toHaveLength(64);
  violations.lost();
  const second = connection();
  violations.connected(second.send);
  expect(second.sent).toEqual([]);
  for (let number = 0; number < 70; number += 1) {
    violations.seen(violation("img-src", "inline"));
  }
  expect(second.sent).toHaveLength(64);
  expect(first.sent).toHaveLength(64);
});
