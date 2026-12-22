// The page tests' one configuration. `cargo xtask page-tests` runs them, on
// the pinned Node, Playwright and browsers, and names the installed programs
// and the folder for what a failed test leaves.
import { defineConfig } from "@playwright/test";

/**
 * The tag of a scenario whose layer is `Page, all` in the acceptance
 * documents: it runs in every browser. A test without it is of the layer
 * `Page` and runs in Chromium alone.
 */
const ALL = /@all/;

export default defineConfig({
  testDir: "tests",
  outputDir: process.env.CLIMON2_PAGE_RESULTS,
  fullyParallel: true,
  forbidOnly: true,
  retries: 0,
  reporter: "list",
  // The one place that names real time, as `give_up.rs` is for the Rust tests:
  // a test waits for an effect, and these limits, five minutes, only end one
  // that hangs. ESLint fails on a shorter one.
  timeout: 300_000,
  expect: { timeout: 300_000 },
  use: { trace: "retain-on-failure" },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    { name: "firefox", use: { browserName: "firefox" }, grep: ALL },
    { name: "webkit", use: { browserName: "webkit" }, grep: ALL },
  ],
});
