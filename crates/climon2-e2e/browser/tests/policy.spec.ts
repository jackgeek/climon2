// The page under the content security policy that every answer carries
// (#1331; resolution #1014, items 7 to 9): the page as it ships breaks none
// of it, and the policy does refuse what it is there to refuse.
import { expect, test } from "../harness";
import { pair } from "../pairing";

/** The policy of every answer, written out by hand from the resolution. */
const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; " +
  "connect-src 'self'; img-src 'self' data:; font-src 'self'; manifest-src 'self'; " +
  "worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; " +
  "require-trusted-types-for 'script'; trusted-types climon2-worker";

declare global {
  /** The directive of each policy violation the page reported, in order. */
  var violations: string[];
}

test("the page breaks none of its policy, and text cannot become markup @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await page.addInitScript(() => {
    globalThis.violations = [];
    document.addEventListener("securitypolicyviolation", (event) => {
      globalThis.violations.push(event.effectiveDirective);
    });
  });

  const response = await page.goto(web.address);
  expect(response?.headers()["content-security-policy"]).toBe(POLICY);

  // The page loads, pairs, signs in, takes input and is resized.
  await pair(page, web, clocks, used);
  await page.locator("#terminal").click();
  await page.keyboard.type("hello");
  await page.setViewportSize({ width: 700, height: 400 });
  await expect.poll(() => page.evaluate(() => window.innerWidth)).toBe(700);

  // The control: the browser refuses to turn text into markup, and reports
  // it as a violation. Violations are reported in order, so once this one
  // has arrived, any that the page caused before it has arrived too.
  const refused = await page.evaluate(() => {
    try {
      document.createElement("div").innerHTML = "<b>text</b>";
      return false;
    } catch {
      return true;
    }
  });
  expect(refused).toBe(true);
  await expect
    .poll(() => page.evaluate(() => globalThis.violations))
    .toEqual(["require-trusted-types-for"]);
});
