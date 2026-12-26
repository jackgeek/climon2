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
  const [, first, second] = text.match(/\npage 1\n([^]*)\npage 2\n([^]*)\n\nWhat it had printed:/) ?? [];
  const silent = "no answer, while a new page was drawn 100 times";
  expect(first).toContain("  a frame of the browser: came\n");
  expect(first).toMatch(/before it was asked for a frame: the document is visible, .* its clock stands at 2030-01-01T12:00:00.000Z, and waits for nothing\n/);
  // It still runs what it is asked, and has no frame, wherever it is.
  expect(second).toContain("  before it was asked for a frame: the document is visible, ");
  expect(second).toContain(`  a frame of the browser: ${silent}\n  the same, brought to the front: ${silent}\n  in sight: there is no terminal\n`);
  expect(text).toMatch(new RegExp(`What it had printed:\n\n.* listening on 127.0.0.1:${port} and `));
});

test("a failure keeps how far a page has drawn its session, and none of its text @all", async ({}, info) => {
  const { said, kept } = await failure(info, "a session's output has come and is not drawn");

  expect(said).toHaveLength(1);
  const text = await readFile(kept[0], "utf8");
  const [, before] = text.match(/before it was asked for a frame: (.*)/) ?? [];
  expect(before).toMatch(/the document is visible, .*, and waits for Timeout in \d+ ms/);
  expect(before).toMatch(/1 of its \d+ rows show something, and its renderer does not wait for a frame of the clock$/);
  expect(text).toContain("  in sight: the browser says that the terminal is in sight\n  a frame of its clock: came\n");
  // A frame of its clock drew what had come: the page had only waited for it.
  expect(text).toMatch(/after those: .* 2 of its \d+ rows show something/);
  const [, came, drawn] =
    text.match(/connection 1: open, asked for a session \d+ times, selection live, whose show came, last show \d+ with (\d+) bytes, drawn up to (\d+) bytes of show \d+\n/) ?? [];
  expect(Number(came) - Number(drawn)).toBe("\r\nnever drawn".length);
  expect(text).not.toMatch(/ready|never drawn|Fixture/);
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
