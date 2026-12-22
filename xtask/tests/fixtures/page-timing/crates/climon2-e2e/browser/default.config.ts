// Playwright's own limits are 30 s for a test and 5 s for `expect`, so a
// configuration that sets neither has two that are too short.
import { defineConfig } from "@playwright/test";

export default defineConfig({ testDir: "tests" }); // fault: short-limit short-limit
