// Tests that fail, each with a web monitor in a state of its own.
// `tests/kept.spec.ts` runs them and reads what was kept of it.
import { connect } from "node:net";
import { expect, test } from "../harness";
import { Frames } from "../frames";
import { connections } from "../kept";
import { shown } from "../shown";
import { waitFor } from "../web-monitor";

test("half a request waits for the rest", async ({ web, context }) => {
  // A second page, whose next frames never come.
  const second = await context.newPage();
  await second.addInitScript(() => {
    globalThis.IntersectionObserver = class {
      observe() {}
    } as unknown as typeof IntersectionObserver;
    // The browser's own frames, as Playwright keeps them beside its clock.
    const { __pwClock } = globalThis as unknown as { __pwClock: { builtins: object } };
    Object.assign(__pwClock.builtins, { requestAnimationFrame: () => 0 });
  });
  await second.goto("about:blank");
  const visitor = connect(web.port, "127.0.0.1");
  // It is cut off as the web monitor stops.
  visitor.on("error", () => {});
  visitor.write("GET / HTTP/1.1\r\n");
  await waitFor("the web monitor to read it", async () => {
    const end = (await connections(web.port)).find(
      ({ near, state }) => near === `127.0.0.1:${web.port}` && state === "ESTABLISHED",
    );
    return end?.unread === 0 && end.holders[0].includes(`process ${web.pid}`) ? true : undefined;
  });
  expect("the request").toBe("answered");
});

test("its web monitor printed session text", async ({ web, used }) => {
  used.sessionText("to stop");
  await waitFor("its first line", async () => (web.printed().includes("to stop") ? true : undefined));
  expect("one thing").toBe("another");
});

test("a session's output has come and is not drawn", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  // The page's clock stands from here on, so the terminal never comes to it.
  await program.writes("\r\nnever drawn");
  await waitFor("the output to come", async () => (frames.latest.bytes.includes("never drawn") ? true : undefined));
  expect("the output").toBe("drawn");
});
