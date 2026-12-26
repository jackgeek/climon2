// The page tests that run on Windows, in Chromium alone. `cargo xtask
// page-smoke` runs them against the programs of a Windows release zip.
import configuration from "./playwright.config";

export default {
  ...configuration,
  testDir: "windows",
  projects: configuration.projects?.filter((project) => project.name === "chromium"),
};
