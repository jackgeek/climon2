import { defineConfig } from "@playwright/test";

const LIMIT = 300_000;

export default defineConfig({
  timeout: 59_999, // fault: short-limit
  expect: { timeout: 59_999 }, // fault: short-limit
  use: { actionTimeout: 5_000 }, // fault: short-limit
  projects: [
    { name: "no limit at all", timeout: 0 }, // fault: short-limit
    { name: "a limit nobody can read here", timeout: LIMIT }, // fault: short-limit
    { name: "a name in quotes", "timeout": 5_000 }, // fault: short-limit
    { name: "the floor", timeout: 60_000, expect: { timeout: 60_000 } },
    { name: "Playwright's own expect limit", expect: { toPass: {} } }, // fault: short-limit
  ],
});
