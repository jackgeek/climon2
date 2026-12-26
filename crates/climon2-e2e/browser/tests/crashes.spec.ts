// What a failure says when the browser crashed (#2106). Each test runs one
// test of `crashing/`, which fails on purpose, as the page tests are run,
// and reads its failure.
import { failure } from "../failing";
import { expect, test } from "../harness";

const SAYS = "crashed";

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
    const { said } = await failure(info, title);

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
  const { said } = await failure(info, "its page's process ends");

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
    const { said } = await failure(info, title);

    expect(said).toHaveLength(1);
    expect(said.join("\n")).not.toContain(SAYS);
  });
}
