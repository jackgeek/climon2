// Drives the web monitor's page in Chromium for WMEAS-02 and WMEAS-03, on
// the page tests' Node and Playwright. `page.rs` starts it with what to
// measure, gives it a pairing code for each line {"says":"code"}, and reads
// the result, one line {"done":...}. Times are taken in the page, on the
// browser's own clock. It judges nothing: src/web.rs reads what it says.
const { createInterface } = require("node:readline");
const { chromium } = require("@playwright/test");

const asked = JSON.parse(process.argv[1]);
const codes = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
const say = (value) => process.stdout.write(`${JSON.stringify(value)}\n`);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const until = () => performance.now() + asked.seconds * 1000;

/** A key or a load that takes longer is one that never completed, in ms. */
const LIMIT = { key: 5_000, load: 60_000 };
/** The letters of a line before Enter starts another. */
const LINE = 40;

/** What is run in each page: the text of the rows that show something, as the browser has it. */
const ROWS = () => {
  window.shownRows = () =>
    Array.from(document.querySelectorAll("#terminal .xterm-rows > *"), (row) =>
      row.textContent.replaceAll("\u00a0", " ").trimEnd(),
    ).filter((row) => row !== "");
};

/** A page of a new browser that is paired and has signed in. */
async function paired(browser) {
  const context = await browser.newContext({ viewport: { width: 1600, height: 1000 } });
  await context.addInitScript(ROWS);
  const page = await context.newPage();
  await page.goto(asked.address);
  const box = page.locator("#pairing .box").first();
  await box.waitFor();
  say({ says: "code" });
  const { value: code } = await codes.next();
  await box.focus();
  await page.keyboard.type(code);
  await page.keyboard.press("Enter");
  await page.locator("#terminal .xterm-screen").waitFor();
  return page;
}

/** Shows the session `title` in `page`, until its first output is drawn. */
async function shows(page, title, text) {
  await page.locator("#sessions button").filter({ hasText: title }).click();
  await page.waitForFunction((text) => shownRows().some((row) => row.includes(text)), text);
}

/** The size of the terminal as `page` draws it, and of one cell in CSS pixels. */
function size(page) {
  return page.evaluate(() => {
    const rows = document.querySelector("#terminal .xterm-rows");
    const { fontSize, fontFamily } = getComputedStyle(rows);
    const pen = document.createElement("canvas").getContext("2d");
    pen.font = `${fontSize} ${fontFamily}`;
    const row = rows.children[0].getBoundingClientRect();
    const columns = Math.round(row.width / pen.measureText("W").width);
    return { columns, rows: rows.children.length, width: row.width / columns, height: row.height };
  });
}

/** Gives `page` the window in which its terminal has the size asked for. */
async function fits(page) {
  const { columns, rows, width, height } = await size(page);
  const window = page.viewportSize();
  await page.setViewportSize({
    width: Math.ceil(window.width + (asked.columns - columns) * width),
    height: Math.ceil(window.height + (asked.rows - rows) * height),
  });
  await page.waitForFunction(
    (rows) => document.querySelector("#terminal .xterm-rows").children.length === rows,
    asked.rows,
  );
  await sleep(1_000);
}

/** Types one letter, and gives the ms from its key press to the drawn row that ends in it. */
async function key(page, letter, line) {
  await page.evaluate(
    ({ line, limit }) => {
      window.drawn = new Promise((resolve) => {
        let pressed;
        addEventListener("keydown", (event) => { pressed = event.timeStamp; }, { capture: true, once: true });
        const ends = (ms) => {
          observer.disconnect();
          clearTimeout(timer);
          resolve(ms);
        };
        // The page draws in a frame, and this runs at the end of that task.
        const observer = new MutationObserver(() => {
          if (pressed !== undefined && shownRows().at(-1) === line) {
            ends(performance.now() - pressed);
          }
        });
        const timer = setTimeout(() => ends(null), limit);
        const whole = { childList: true, subtree: true, characterData: true };
        observer.observe(document.querySelector("#terminal .xterm-rows"), whole);
      });
    },
    { line, limit: LIMIT.key },
  );
  await page.keyboard.type(letter);
  return page.evaluate(() => window.drawn);
}

/** Types in `page` for the window, a key at a time, and gives each one's ms. */
async function typing(page) {
  const all = [];
  const end = until();
  let line = "";
  while (performance.now() < end) {
    const letter = String.fromCharCode(65 + (all.length % 26));
    line += letter;
    all.push(await key(page, letter, line));
    if (line.length === LINE) {
      await page.keyboard.press("Enter");
      line = "";
    }
    // Not in step with the frames of the screen.
    await sleep(80 + ((all.length * 37) % 50));
  }
  await page.keyboard.press("Enter");
  return all;
}

/** WMEAS-02: alone, then beside a page whose session writes without end. */
async function types(browser) {
  const page = await paired(browser);
  await shows(page, "s001", "started s001");
  await fits(page);
  const alone = await typing(page);
  const other = await paired(browser);
  await shows(other, "s002", "measured output");
  await fits(other);
  const beside = await typing(page);
  // The other one was still written to.
  const before = await other.evaluate(() => shownRows().join("\n"));
  await other.waitForFunction((before) => shownRows().join("\n") !== before, before);
  return { page, probes: { "web-typing": alone, "web-typing-beside": beside }, sent: [] };
}

/** One load of the page with nothing in the browser's cache: its ms, and the bytes it was sent. */
async function load(page) {
  const client = await page.context().newCDPSession(page);
  const sent = { files: 0, socket: 0 };
  let last = performance.now();
  client.on("Network.loadingFinished", ({ encodedDataLength }) => {
    sent.files += encodedDataLength;
  });
  client.on("Network.webSocketFrameReceived", ({ response }) => {
    // Binary messages come as base64.
    const { opcode, payloadData } = response;
    sent.socket += Buffer.byteLength(payloadData, opcode === 2 ? "base64" : "utf8");
    last = performance.now();
  });
  await client.send("Network.enable");
  await client.send("Network.setCacheDisabled", { cacheDisabled: true });
  await page.goto(asked.address);
  const painted = await page.waitForFunction(() => window.painted, null, { timeout: LIMIT.load })
    .then((painted) => painted.jsonValue(), () => null);
  // The rest of what was on its way.
  while (performance.now() - last < 500) {
    await sleep(50);
  }
  await client.detach();
  return { painted, sent };
}

/** WMEAS-03: loads the page again and again, each time to the session it showed. */
async function loads(browser) {
  const page = await paired(browser);
  await shows(page, "s001", asked.marker);
  await fits(page);
  await page.addInitScript((marker) => {
    const observer = new MutationObserver(() => {
      if (shownRows().includes(marker)) {
        observer.disconnect();
        window.painted = performance.now();
      }
    });
    observer.observe(document, { childList: true, subtree: true, characterData: true });
  }, asked.marker);
  const all = [];
  const end = until();
  while (performance.now() < end) {
    all.push(await load(page));
  }
  const probes = { "page-load": all.map(({ painted }) => painted) };
  return { page, probes, sent: all.map(({ sent }) => sent) };
}

async function main() {
  const browser = await chromium.launch();
  try {
    const measure = { "web-typing": types, "web-load": loads }[asked.measure];
    const { page, probes, sent } = await measure(browser);
    const { columns, rows } = await size(page);
    say({ done: { browser: `Chromium ${browser.version()}`, columns, rows, probes, sent } });
  } finally {
    await browser.close();
  }
}

main().then(
  () => process.exit(0),
  (error) => {
    console.error(error);
    process.exit(1);
  },
);
