// The helpers that take a page's browser offline are in the file of this name,
// the one place that may.
import type { BrowserContext } from "@playwright/test";

export async function goesOffline(context: BrowserContext): Promise<void> {
  await context.setOffline(true);
}

export async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 50)); // fault: sleep
}
