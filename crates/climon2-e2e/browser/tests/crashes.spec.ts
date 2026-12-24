// What a failure says when the browser crashed (#2106). Each test runs one
// test of `crashing/`, which fails on purpose, as the page tests are run,
// and reads its failure.
import { execFile } from "node:child_process";
import { createRequire } from "node:module";
import { join } from "node:path";
import type { TestInfo } from "@playwright/test";
import { expect, test } from "../harness";

/** A part of the report of a run: a file of tests or a group in one. */
interface Suite {
  suites?: Suite[];
  specs?: { title: string; tests: { results: { errors: { message: string }[] }[] }[] }[];
}

const SAYS = "crashed";

function errors(suite: Suite): string[] {
  return [
    ...(suite.suites ?? []).flatMap(errors),
    ...(suite.specs ?? [])
      .flatMap(({ tests }) => tests.flatMap(({ results }) => results.flatMap((one) => one.errors)))
      .map(({ message }) => message),
  ];
}

/** What the one test of `crashing/` that fails under `title` says, each error by itself. */
async function failure(info: TestInfo, title: string): Promise<string[]> {
  const folder = join(__dirname, "..");
  const cli = createRequire(__filename).resolve("@playwright/test/cli");
  const args = [cli, "test", "--config", "crashing.config.ts", "--reporter", "json"];
  args.push("--project", info.project.name, "--grep", title);
  const env = { ...process.env, CLIMON2_PAGE_RESULTS: info.outputPath("crashing") };
  const [status, out, err] = await new Promise<[unknown, string, string]>((resolve) => {
    execFile(process.execPath, args, { cwd: folder, env }, (error, out, err) =>
      resolve([error?.code, out, err]),
    );
  });
  expect(status, out + err).toBe(1);
  const report = JSON.parse(out) as Suite & { stats: { unexpected: number } };
  expect(report.stats.unexpected, out + err).toBe(1);
  return errors(report);
}

const KILLED = {
  chromium: "with SIGKILL",
  firefox: "with SIGKILL",
  webkit: "with status 137, which stands for SIGKILL",
};

/** How the process that Playwright started ends in each of the tests that end their browser. */
const ENDS = {
  "its browser ends by SIGKILL": KILLED,
  // Two of them end in their own way on this one.
  "its browser ends by SIGTERM": {
    chromium: "with status 143, which stands for SIGTERM",
    firefox: "with SIGTERM",
    webkit: "with status 0",
  },
  // The test itself passes, and the checks at its end have no browser.
  "its browser ends after its last step": KILLED,
};

for (const [title, ends] of Object.entries(ENDS)) {
  test(`a failure names the browser and how it ended when ${title} @all`, async ({
    browserName,
  }, info) => {
    const said = await failure(info, title);

    expect(said.at(-1)).toMatch(
      new RegExp(
        `^Error: The browser crashed: ${browserName}\\S* \\(process \\d+\\) ended by itself, ${ends[browserName]}\\.`,
      ),
    );
    expect(said.filter((error) => error.includes(SAYS))).toHaveLength(1);
  });
}

test("a failure tells a page that crashed from a browser that did @all", async ({
  browserName,
}, info) => {
  const said = await failure(info, "its page's process ends");

  expect(said.at(-1)).toMatch(
    new RegExp(`^Error: A page crashed: .* http://localhost:\\d+/.* ${browserName}`),
  );
  expect(said.join("\n")).not.toContain("The browser crashed");
});

const BLAMELESS = [
  "it closes its browser and fails",
  "it fails for another reason",
  // Of the two tests there the first passes.
  "a page crashed in the test before",
];
for (const title of BLAMELESS) {
  test(`no browser is blamed for a test when ${title} @all`, async ({}, info) => {
    const said = await failure(info, title);

    expect(said).toHaveLength(1);
    expect(said.join("\n")).not.toContain(SAYS);
  });
}
