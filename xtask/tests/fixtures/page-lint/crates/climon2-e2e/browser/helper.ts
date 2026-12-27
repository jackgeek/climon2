// Test code beside the tests is held to the same rules, and may take
// Playwright's own `test`, as the harness does.
import { type BrowserContext, test as base } from "@playwright/test";

export const test = base.extend({});

export async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 50)); // fault: sleep
}

export async function leaves(context: BrowserContext): Promise<void> {
  await context.setOffline(true); // fault: offline-first
}
