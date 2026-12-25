import { expect, test } from "bun:test";
import { type Address, Once, scanned } from "../src/link";

/** A tab's address, and each path that was put in its place, in order. */
class Tab implements Address {
  readonly replaced: string[] = [];
  /** Whether the browser lets the page change its address. */
  allows = true;

  constructor(
    public hash: string,
    readonly path = "/",
  ) {}

  replace(path: string): void {
    if (!this.allows) {
      throw new Error("SecurityError");
    }
    this.replaced.push(path);
    this.hash = "";
  }
}

test("the code of a QR code's link is taken out of the address and given", () => {
  const tab = new Tab("#pair=7KQ2M4XP");
  expect(scanned(tab)).toBe("7KQ2M4XP");
  expect(tab.replaced).toEqual(["/"]);
  // The address holds no code any more: a reload finds none.
  expect(scanned(tab)).toBeNull();
  expect(tab.replaced).toEqual(["/"]);

  // The rest of the address stays as it was.
  const deep = new Tab("#pair=abcd2345", "/index.html?build=9f31c2d07a4be815");
  expect(scanned(deep)).toBe("abcd2345");
  expect(deep.replaced).toEqual(["/index.html?build=9f31c2d07a4be815"]);
});

test("the address is changed before the code is read out of it", () => {
  const order: string[] = [];
  const address: Address = {
    get hash() {
      order.push("read");
      return "#pair=7KQ2M4XP";
    },
    path: "/",
    replace: () => void order.push("replace"),
  };
  expect(scanned(address)).toBe("7KQ2M4XP");
  expect(order).toEqual(["read", "replace"]);
});

test("an address that holds no pairing code is left as it is", () => {
  for (const hash of ["", "#", "#pair", "#terminal", "#PAIR=7KQ2M4XP", "#xpair=7KQ2M4XP", "# pair=7KQ2M4XP"]) {
    const tab = new Tab(hash);
    expect(scanned(tab)).toBeNull();
    expect(tab.replaced).toEqual([]);
    expect(tab.hash).toBe(hash);
  }
});

test("what is no pairing code is taken out of the address and not entered", () => {
  for (const held of [
    "",
    "7KQ2M4X",
    "7KQ2M4XPQ",
    "7KQ2 M4XP",
    "7KQ2-M4XP",
    "7KQ2M4X%50",
    "7KQ2M4XP&next=1",
    "7KQ2M4XP\n",
    "\n7KQ2M4XP",
    "7KQ2M4X\u00e9",
    "<script>",
  ]) {
    const tab = new Tab(`#pair=${held}`);
    expect(scanned(tab)).toBeNull();
    expect(tab.replaced).toEqual(["/"]);
  }
});

test("a code that could not be taken out of the address is not used", () => {
  const tab = new Tab("#pair=7KQ2M4XP");
  tab.allows = false;
  expect(scanned(tab)).toBeNull();
  expect(tab.replaced).toEqual([]);
});

test("a code is entered once", () => {
  const once = new Once("7KQ2M4XP");
  expect(once.take()).toBe("7KQ2M4XP");
  expect(once.take()).toBeNull();
  expect(once.take()).toBeNull();
  expect(new Once(null).take()).toBeNull();
  // So is the number of a notification, of which 0 is one.
  const number = new Once(0);
  expect(number.take()).toBe(0);
  expect(number.take()).toBeNull();
});
