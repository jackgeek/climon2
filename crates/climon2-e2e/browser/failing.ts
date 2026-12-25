// Runs one of the tests that fail on purpose, those of `crashing/`, as the
// page tests are run, and gives what is left of its failure.
import { execFile } from "node:child_process";
import { createRequire } from "node:module";
import type { TestInfo } from "@playwright/test";
import { expect } from "@playwright/test";

/** One run of one test, as the report has it. */
interface Result {
  errors: { message: string }[];
  attachments: { name: string; path?: string }[];
}

/** A part of the report of a run: a file of tests or a group in one. */
interface Suite {
  suites?: Suite[];
  specs?: { title: string; tests: { results: Result[] }[] }[];
}

function results(suite: Suite): Result[] {
  return [
    ...(suite.suites ?? []).flatMap(results),
    ...(suite.specs ?? []).flatMap(({ tests }) => tests.flatMap(({ results }) => results)),
  ];
}

/** What a failure left. */
export interface Failure {
  /** What it says, each error by itself. */
  said: string[];
  /** The files named `web monitor` that were kept, of every test that ran. */
  kept: string[];
}

/**
 * Runs the test of `crashing/` that fails under `title`, in the browser of
 * the test of `info`. A title of a group runs all of its tests, and one of
 * them fails.
 */
export async function failure(info: TestInfo, title: string): Promise<Failure> {
  const cli = createRequire(__filename).resolve("@playwright/test/cli");
  const args = [cli, "test", "--config", "crashing.config.ts", "--reporter", "json"];
  args.push("--project", info.project.name, "--grep", title);
  const env = { ...process.env, CLIMON2_PAGE_RESULTS: info.outputPath("crashing") };
  const [status, out, err] = await new Promise<[unknown, string, string]>((resolve) => {
    execFile(process.execPath, args, { cwd: __dirname, env }, (error, out, err) =>
      resolve([error?.code, out, err]),
    );
  });
  expect(status, out + err).toBe(1);
  const report = JSON.parse(out) as Suite & { stats: { unexpected: number } };
  expect(report.stats.unexpected, out + err).toBe(1);
  const all = results(report);
  const attached = all.flatMap(({ attachments }) => attachments);
  return {
    said: all.flatMap(({ errors }) => errors.map(({ message }) => message)),
    kept: attached.flatMap(({ name, path }) => (name === "web monitor" && path ? [path] : [])),
  };
}
