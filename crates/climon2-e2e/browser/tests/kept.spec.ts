// What is kept of the web monitor of a test that failed (#2166). The tests
// that fail are those of `crashing/`.
import { readFile, stat } from "node:fs/promises";
import { connect } from "node:net";
import { basename, dirname, join } from "node:path";
import { failure } from "../failing";
import { expect, test } from "../harness";
import { KEPT, connections } from "../kept";
import { waitFor } from "../web-monitor";

test("a failure keeps the connections and what was printed beside the trace", async ({}, info) => {
  const { said, kept } = await failure(info, "half a request waits for the rest");

  expect(said).toHaveLength(1);
  expect(kept).toHaveLength(1);
  expect(basename(kept[0])).toBe(KEPT);
  expect((await stat(join(dirname(kept[0]), "trace.zip"))).isFile()).toBe(true);
  const text = await readFile(kept[0], "utf8");
  const [, process, port] = text.match(/^The web monitor, process (\d+), ran [^]* at its port (\d+):/) ?? [];
  const web = `climon2-web \\(process ${process}\\)`;
  // Both listeners, and both ends of the connection, all of whose bytes were read.
  for (const address of [`127\\.0\\.0\\.1:${port} from 0\\.0\\.0\\.0:0`, `\\[::1\\]:${port} from \\[::\\]:0`]) {
    expect(text).toMatch(new RegExp(`^${address} LISTEN, unread 0, unsent 0, held by ${web}$`, "m"));
  }
  expect(text).toMatch(
    new RegExp(`^127.0.0.1:${port} from \\S+ ESTABLISHED, unread 0, unsent 0, held by ${web}$`, "m"),
  );
  expect(text).toMatch(
    new RegExp(`^\\S+ from 127.0.0.1:${port} ESTABLISHED, unread 0, unsent 0, held by \\S.* \\(process \\d+\\)$`, "m"),
  );
  expect(text).toContain("\npage 1: drawn\npage 2: not drawn, while a new page was drawn 100 times\n");
  expect(text).toMatch(new RegExp(`What it had printed:\n\n.* listening on 127.0.0.1:${port} and `));
});

test("what was printed is left out when it holds what the test used", async ({}, info) => {
  const { said, kept } = await failure(info, "its web monitor printed session text");

  expect(said).toHaveLength(1);
  const text = await readFile(kept[0], "utf8");
  expect(text).toContain("(left out: session text the run used is in the web monitor's terminal output");
  expect(text).toMatch(/ LISTEN, /);
  expect(text).not.toContain("to stop");
});

test("a test that passes keeps nothing", async ({}, info) => {
  // Of the two tests there the first passes.
  expect((await failure(info, "a page crashed in the test before")).kept).toHaveLength(1);
});

test("a request that the web monitor has not accepted shows as that, and is answered", async ({
  web,
}) => {
  const request = "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
  process.kill(web.pid, "SIGSTOP");
  try {
    const visitor = connect(web.port, "127.0.0.1").setEncoding("utf8");
    let answer = "";
    visitor.on("data", (text) => {
      answer += text;
    });
    visitor.write(request);
    const near = `127.0.0.1:${web.port}`;
    await waitFor("the request to reach the port", async () => {
      const ends = await connections(web.port);
      const waiting = ends.find((end) => end.near === near && end.state === "ESTABLISHED");
      return waiting?.unread === request.length ? true : undefined;
    });

    const ends = (await connections(web.port)).filter((end) => end.near === near);
    expect(ends).toHaveLength(2);
    expect(ends.find(({ state }) => state === "LISTEN")).toMatchObject({ unread: 1 });
    expect(ends.find(({ state }) => state === "ESTABLISHED")).toMatchObject({
      holders: ["no program"],
      unsent: 0,
    });

    process.kill(web.pid, "SIGCONT");
    await waitFor("the answer", async () => (answer.startsWith("HTTP/1.1 200 OK\r\n") ? true : undefined));
  } finally {
    process.kill(web.pid, "SIGCONT");
  }
});
