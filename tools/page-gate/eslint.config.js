// What ESLint holds the web monitor's TypeScript to. The quality gate
// (xtask/src/page_gate/lint.rs) runs it, and first proves it on
// xtask/tests/fixtures/page-lint, where a comment names the fault of each
// line. There is no list of allowed faults, and no comment turns a rule off.
//
// In all of it, no comment turns the type check off.
//
// The page's tests use no real timers (AGENTS.md, "Tests use no real
// timers"): what `cargo test -p xtask --test test_timing` is for the Rust
// tests, this is for the TypeScript ones, the page's unit tests and the Page
// tests. The one place that may name real time is the Playwright
// configuration, whose limits only end a hung test.
//
// A Page test takes its browser offline by a helper, which ends the page's
// connection first.
import parser from "@typescript-eslint/parser";
import playwright from "eslint-plugin-playwright";

const SCRIPTS = "**/*.{ts,tsx,mts,cts,js,jsx,mjs,cjs}";
const PAGE_TESTS = "crates/climon2-e2e/browser";
const PAGE = "crates/climon2-web/page";
const UNIT_TESTS = `${PAGE}/tests`;
/** Has the helpers that take a page's browser offline, and so may do it. */
const ATTEMPTS = `${PAGE_TESTS}/attempts.ts`;
/** Playwright's configuration, held to rules of its own. */
const CONFIGURATION = `${PAGE_TESTS}/*.config.*`;

/** The floor of a limit that only ends a hung test, in ms, as `give_up.rs` has. */
const FLOOR = 60_000;

const PLAYWRIGHT = "/^(@playwright\\u002ftest|playwright(-core)?(\\u002f.*)?)$/";
const HARNESS = "/^(\\.\\.\\u002f)+harness$/";
const TIMER = "/^set(Timeout|Interval)$/";
const GLOBAL = "/^(globalThis|window|self|global)$/";

/**
 * Code a Page test hands to the browser. It runs in the page, whose clock
 * the harness has stopped, so its timers and its `Date` are not real.
 */
const IN_PAGE =
  "CallExpression[callee.property.name=/^(evaluate|evaluateAll|evaluateHandle|addInitScript|waitForFunction)$/] > :function *";

/** `rules` as options of `no-restricted-syntax`: each fault's name, what to do, and where it is. */
function faults(rules) {
  return rules.flatMap(([name, advice, ...selectors]) =>
    selectors.map((selector) => ({ selector, message: `${name}: ${advice}` })),
  );
}

/** Reading the clock or setting a timer. `except` leaves out what matches it. */
function realTime(except = "") {
  const outside = except && `:not(${except})`;
  return [
    [
      "sleep",
      "wait for an effect, and move the clock the test owns.",
      `CallExpression > Identifier[name=${TIMER}]${outside}`,
      `VariableDeclarator > Identifier.init[name=${TIMER}]${outside}`,
      `MemberExpression[object.name=${GLOBAL}][property.name=${TIMER}]${outside}`,
      "ImportDeclaration[source.value=/^(node:)?timers(\\u002fpromises)?$/]",
      "MemberExpression[property.name='waitForTimeout']",
      "MemberExpression[object.name='Bun'][property.name=/^sleep(Sync)?$/]",
    ],
    [
      "real-clock",
      "read the clock the test owns.",
      `MemberExpression[object.name=/^(Date|performance)$/][property.name='now']${outside}`,
      `MemberExpression[object.property.name=/^(Date|performance)$/][property.name='now']${outside}`,
      `NewExpression[callee.name='Date'][arguments.length=0]${outside}`,
      `CallExpression[callee.name='Date']${outside}`,
      "MemberExpression[object.name='process'][property.name=/^(hrtime|uptime)$/]",
      "MemberExpression[object.name='Bun'][property.name='nanoseconds']",
    ],
  ];
}

const CHOSEN_LIMIT = [
  "chosen-limit",
  "a test chooses no limit: Playwright's configuration, or the gate, sets the one that ends a hung test.",
  "ObjectExpression > Property[key.name=/^(timeout|\\w+Timeout)$/]",
  "ObjectExpression > Property[key.value=/^(timeout|\\w+Timeout)$/]",
  `CallExpression[callee.property.name=/^set(Default(Navigation)?)?Timeout$/]:not([callee.object.name=${GLOBAL}])`,
  "CallExpression[callee.name='setDefaultTimeout']",
];

/** The limits of the unit tests' `test(name, body, limit)`. */
const UNIT_LIMIT = [
  CHOSEN_LIMIT[0],
  CHOSEN_LIMIT[1],
  "CallExpression[callee.name=/^(test|it)$/] > :matches(Literal, Identifier).arguments:nth-child(3)",
];

const REAL_PAGE = [
  "real-page",
  "take `test` from the harness, which stops the page's clock, and leave it stopped.",
  `ImportDeclaration:not([source.value=${HARNESS}]) > ImportSpecifier[imported.name='test']`,
  `ImportDeclaration[source.value=${PLAYWRIGHT}] > :matches(ImportDefaultSpecifier, ImportNamespaceSpecifier)`,
  "MemberExpression[object.property.name='clock'][property.name=/^(install|resume)$/]",
];

/** A browser that goes offline by anything but the helpers of `ATTEMPTS`. */
const OFFLINE_FIRST = [
  "offline-first",
  "call goesOffline, which ends the connection first: Chromium may hold back the end of one for a minute once it is offline. Where that does not fit, call onlyOffline and say why.",
  "CallExpression[callee.property.name='setOffline']:not([arguments.0.value=false])",
];

const TEST_LIMIT = "Property[key.name='timeout']";
const EXPECT = "Property[key.name='expect']";
const LIMIT = "Property[key.name=/^(timeout|\\w+Timeout)$/]";
const SHORT_LIMIT = [
  "short-limit",
  `write each limit as a plain number of at least ${FLOOR} ms, and set both the test's and expect's: Playwright's own are shorter.`,
  `${LIMIT}[value.value<${FLOOR}]`,
  `${LIMIT}:not([value.raw=/^[0-9_]+$/])`,
  // A limit under a name written as a string.
  "Property[key.value=/^(timeout|\\w+Timeout)$/]",
  `CallExpression[callee.name='defineConfig'] > ObjectExpression:not(:has(> ${TEST_LIMIT}))`,
  `CallExpression[callee.name='defineConfig'] > ObjectExpression:not(:has(> ${EXPECT}))`,
  // A project's `expect` replaces the whole of the configuration's.
  `${EXPECT} > ObjectExpression:not(:has(> ${TEST_LIMIT}))`,
];

/**
 * A comment that turns the type check off, matched where TypeScript looks
 * for one: at the start of a line comment, and of a block's last line. Named
 * anywhere else, or in a string, it turns nothing off.
 */
const TYPE_CHECK_OFF = {
  Line: /^\/?\s*@ts-(ignore|expect-error|nocheck)/i,
  Block: /^[\s/*]*@ts-(ignore|expect-error|nocheck)/i,
};

const typeCheckOff = {
  create: ({ report, sourceCode }) => ({
    Program() {
      for (const { type, value, loc } of sourceCode.getAllComments()) {
        const lastLine = value.split(/[\n\r\u2028\u2029]/).at(-1);
        if (TYPE_CHECK_OFF[type]?.test(lastLine)) {
          report({ loc: loc.end, message: "no comment turns the type check off: correct the type." });
        }
      }
    },
  }),
};

function restricted(...rules) {
  return { "no-restricted-syntax": ["error", ...faults(rules)] };
}

export default [
  {
    // The parts whose types the gate checks (xtask/src/page_gate/types.rs).
    files: [`${PAGE}/src/${SCRIPTS}`, `${UNIT_TESTS}/${SCRIPTS}`, `${PAGE}/build.ts`, `${PAGE_TESTS}/${SCRIPTS}`],
    languageOptions: { parser },
    linterOptions: { noInlineConfig: true },
    plugins: { gate: { rules: { "type-check-off": typeCheckOff } } },
    rules: { "gate/type-check-off": "error" },
  },
  {
    files: [`${UNIT_TESTS}/${SCRIPTS}`],
    rules: restricted(...realTime(), CHOSEN_LIMIT, UNIT_LIMIT),
  },
  {
    files: [`${PAGE_TESTS}/${SCRIPTS}`],
    plugins: { playwright },
    rules: {
      "playwright/no-wait-for-timeout": "error",
      "playwright/no-slowed-test": "error",
      "playwright/no-networkidle": "error",
      ...restricted(...realTime(IN_PAGE), CHOSEN_LIMIT, OFFLINE_FIRST),
    },
  },
  {
    files: [ATTEMPTS],
    rules: restricted(...realTime(IN_PAGE), CHOSEN_LIMIT),
  },
  {
    files: [`${PAGE_TESTS}/tests/${SCRIPTS}`],
    rules: restricted(...realTime(IN_PAGE), CHOSEN_LIMIT, OFFLINE_FIRST, REAL_PAGE),
  },
  {
    files: [CONFIGURATION],
    rules: restricted(...realTime(), SHORT_LIMIT),
  },
];
