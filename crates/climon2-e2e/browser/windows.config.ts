// The Windows set: the page tests that run on Windows too, in Chromium alone.
// `cargo xtask page-smoke` runs them against the programs of a Windows release
// zip, whose clocks no test moves: `machine.ts` has what differs there. A test
// is in the set with `@windows` in its title.
import configuration from "./playwright.config";

export default {
  ...configuration,
  grep: /@windows/,
  projects: configuration.projects?.filter((project) => project.name === "chromium"),
};
