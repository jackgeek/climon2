// The tests that fail on purpose, most of them because their browser
// crashes. `tests/crashes.spec.ts` runs them, each by its title and in the
// browser it runs in itself, and reads what the failure says.
import configuration from "./playwright.config";

export default {
  ...configuration,
  testDir: "crashing",
  projects: configuration.projects?.map((project) => ({ ...project, grep: undefined })),
};
