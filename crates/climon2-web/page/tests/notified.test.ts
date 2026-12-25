import { expect, test } from "bun:test";
import { PLAIN, goes, numbered, shown, taken, tapped } from "../src/notified";

// Each expectation is written from WPUSH-09 and WPUSH-10 of the web monitor
// acceptance documents, from resolution #927, items 26, 27 and 34, and from
// the protocol's page of the notification payload.

const HERE = "https://web.example.com";

/** A payload as the web monitor sends it, with `changes` to what it declares. */
function payload(changes: object = {}, mark: unknown = 8030): string {
  const notification = {
    title: "laptop: web • npm run dev",
    body: "Needs attention",
    navigate: `${HERE}/#notification=4821093377190`,
    tag: "4821093377190",
    ...changes,
  };
  return JSON.stringify({ web_push: mark, notification });
}

test("WPUSH-10 a payload is shown exactly as it declares itself", () => {
  expect(shown(payload())).toEqual({
    title: "laptop: web • npm run dev",
    body: "Needs attention",
    tag: "4821093377190",
    navigate: `${HERE}/#notification=4821093377190`,
  });
  // Text is text: nothing of it is read as anything else.
  const marked = shown(payload({ title: "<b>a</b>", body: "\u202e<i>" }));
  expect(marked.title).toBe("<b>a</b>");
  expect(marked.body).toBe("\u202e<i>");
  // The words of a browser that hides names, and the test notification.
  expect(shown(payload({ title: "climon2", body: "Notifications are on", tag: "7" }))).toEqual({
    title: "climon2",
    body: "Notifications are on",
    tag: "7",
    navigate: `${HERE}/#notification=4821093377190`,
  });
  // An empty text is still what was given.
  expect(shown(payload({ title: "", body: "", tag: "" }))).toMatchObject({ title: "", body: "", tag: "" });
});

test("WPUSH-10 what is no payload is shown as fixed words that name no session", () => {
  expect(PLAIN).toEqual({ title: "climon2", body: "", tag: "", navigate: "" });
  const none = [
    undefined,
    "",
    "not JSON",
    "null",
    "7",
    '"text"',
    "[]",
    "{}",
    '{"web_push":8030}',
    '{"web_push":8030,"notification":null}',
    '{"web_push":8030,"notification":[]}',
    '{"web_push":8030,"notification":"text"}',
    // Another format, or none.
    payload({}, 8031),
    payload({}, "8030"),
    payload({}, null),
    '{"notification":{"title":"a","body":"b","navigate":"c","tag":"d"}}',
    // A field that is missing, or is no text.
    payload({ title: undefined }),
    payload({ body: undefined }),
    payload({ navigate: undefined }),
    payload({ tag: undefined }),
    payload({ title: 7 }),
    payload({ body: null }),
    payload({ navigate: {} }),
    payload({ tag: 7 }),
    // A field that the web monitor never sends.
    payload({ icon: `${HERE}/icon.png` }),
    payload({ actions: [] }),
    // As many fields as it has, and one of them another.
    payload({ tag: undefined, icon: "x" }),
    '{"web_push":8030,"other":{"title":"a","body":"b","navigate":"c","tag":"d"}}',
    '{"web_push":8030,"notification":"text"}',
    '{"web_push":8030,"notification":["a","b","c","d"]}',
    JSON.stringify({ ...JSON.parse(payload()), more: true }),
  ];
  for (const data of none) {
    expect(shown(data), `${data}`).toEqual(PLAIN);
  }
});

test("WPUSH-09 a tap goes to the page's own address with the number of its notification", () => {
  expect(goes(`${HERE}/#notification=4821093377190`, HERE)).toEqual({
    address: `${HERE}/#notification=4821093377190`,
    number: 4821093377190,
  });
  expect(goes(`${HERE}/#notification=0`, HERE)).toEqual({ address: `${HERE}/#notification=0`, number: 0 });
  // The greatest number that the web monitor draws.
  expect(goes(`${HERE}/#notification=9007199254740991`, HERE).number).toBe(9007199254740991);
  // At `localhost` as at a public address.
  const local = "http://localhost:7280";
  expect(goes(`${local}/#notification=12`, local)).toEqual({ address: `${local}/#notification=12`, number: 12 });
});

test("WPUSH-09 a tap on anything else opens the web view and carries nothing", () => {
  const plain = { address: `${HERE}/`, number: null };
  for (const navigate of [
    undefined,
    null,
    7,
    {},
    "",
    PLAIN.navigate,
    // Another address, whatever it ends with.
    "https://other.example.com/#notification=7",
    // One as long as the page's own.
    "https://bad.example.com/#notification=7",
    "https://web.example.com.other.example/#notification=7",
    `${HERE}:8443/#notification=7`,
    "http://web.example.com/#notification=7",
    `https://user@web.example.com/#notification=7`,
    `javascript:alert(1)//${HERE}/#notification=7`,
    `data:text/html,${HERE}/#notification=7`,
    // Another path of the page's own address, or more than the number.
    `${HERE}/pair#notification=7`,
    `${HERE}/?x=1#notification=7`,
    `${HERE}//#notification=7`,
    `${HERE}#notification=7`,
    `${HERE}/#notification=7&pair=7KQ2M4XP`,
    `${HERE}/#pair=7KQ2M4XP`,
    `${HERE}/#notification=`,
    `${HERE}/#notification=-1`,
    `${HERE}/#notification=1.5`,
    `${HERE}/#notification=1e3`,
    `${HERE}/#notification=0x10`,
    `${HERE}/#notification=07`,
    `${HERE}/#notification= 7`,
    `${HERE}/#notification=7\n`,
    `${HERE}/#Notification=7`,
    // One more than a page holds exactly, and a longer one.
    `${HERE}/#notification=9007199254740992`,
    `${HERE}/#notification=99999999999999999`,
    ` ${HERE}/#notification=7`,
  ]) {
    expect(goes(navigate, HERE), `${navigate}`).toEqual(plain);
  }
});

test("the number of a notification is read from the end of an address, and nothing else is", () => {
  expect(numbered("#notification=7")).toBe(7);
  expect(numbered("#notification=0")).toBe(0);
  expect(numbered("#notification=10")).toBe(10);
  expect(numbered("#notification=9007199254740991")).toBe(9007199254740991);
  for (const hash of [
    "",
    "#",
    "#notification=",
    "notification=7",
    "x#notification=7",
    "##notification=7",
    "#notification=7x",
    "#notification=x7",
    "#notification=00",
    "#notification=01",
    "#notification=7 ",
    "#notification=9007199254740992",
    "#notification=9007199254740993",
    "#notification=10000000000000000",
    "#pair=7KQ2M4XP",
  ]) {
    expect(numbered(hash), hash).toBeNull();
  }
});

/** A tab at `hash`, and what its address became. */
function tab(hash: string, replace?: (path: string) => void) {
  const replaced: string[] = [];
  return { replaced, address: { hash, path: "/?a=1", replace: replace ?? ((path: string) => replaced.push(path)) } };
}

test("WPUSH-09 a page that a tap opened takes the number out of its address", () => {
  for (const [hash, number] of [
    ["#notification=4821093377190", 4821093377190],
    ["#notification=0", 0],
    ["#notification=9007199254740991", Number.MAX_SAFE_INTEGER],
  ] as const) {
    const { replaced, address } = tab(hash);
    expect(taken(address)).toBe(number);
    // The address is left without it, in the same entry of the tab's history.
    expect(replaced).toEqual(["/?a=1"]);
  }
});

test("WPUSH-09 an address that holds no notification's number is left as it is", () => {
  for (const hash of ["", "#", "#pair=7KQ2M4XP", "#notification=", "#notification=abc", "#notification=1&x", "#notification=9007199254740992", "#notification=-1", "#Notification=1"]) {
    const { replaced, address } = tab(hash);
    expect(taken(address), hash).toBeNull();
    expect(replaced, hash).toEqual([]);
  }
});

test("WPUSH-09 a number that cannot be taken out of the address is not used", () => {
  const { address } = tab("#notification=7", () => {
    throw new Error("no");
  });
  expect(taken(address)).toBeNull();
});

test("WPUSH-09 an open page takes a tap only from the web monitor's own worker, and only a number", () => {
  const own = { scriptURL: `${HERE}/notify/worker.js` };
  for (const number of [0, 41, Number.MAX_SAFE_INTEGER]) {
    expect(tapped({ data: { notification: number }, source: own }, HERE)).toBe(number);
  }
  const not: unknown[] = [
    null,
    undefined,
    7,
    "7",
    [7],
    {},
    { notification: "7" },
    { notification: null },
    { notification: -1 },
    { notification: 1.5 },
    { notification: Number.MAX_SAFE_INTEGER + 1 },
    { notification: 7, session: "0b7c" },
    { number: 7 },
  ];
  for (const data of not) {
    expect(tapped({ data, source: own }, HERE), JSON.stringify(data)).toBeNull();
  }
  // What another script sent is no tap: another worker, a window, or nobody.
  const data = { notification: 7 };
  const others: unknown[] = [
    { scriptURL: `${HERE}/sw.js` },
    { scriptURL: `${HERE}/notify/worker.js?x` },
    { scriptURL: "https://evil.example.com/notify/worker.js" },
    { scriptURL: `${HERE}.evil.example/notify/worker.js` },
    {},
    null,
    undefined,
  ];
  for (const source of others) {
    expect(tapped({ data, source }, HERE), JSON.stringify(source)).toBeNull();
  }
});
