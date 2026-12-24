// Nothing the emulator would say by itself goes out as input (#1340). The
// session daemon answers what a program asks its terminal, so an answer of
// the page's would come twice, and what a session shows must never type.
// The page is given bytes that the web monitor would never let pass
// (given.ts).
import { given, input } from "../given";
import { expect, test } from "../harness";

test("the terminal answers no question, and what is typed still goes out @all", async ({
  page,
  web,
  clocks,
}) => {
  const questions = [
    // Its attributes, its status and the cursor's place, a mode, a setting.
    ..."\x1b[c \x1b[>c \x1b[=c \x1b[5n \x1b[6n \x1b[?6n \x1b[4$p \x1b[?25$p \x1bP$qm\x1b\\".split(" "),
    // Its colours, its size and its title.
    ...[4, 10, 11, 12].map((colour) => `\x1b]${colour === 4 ? "4;1" : colour};?\x07`),
    ..."\x1b[14t \x1b[16t \x1b[18t \x1b[19t \x1b[21t \x05 \x1bZ".split(" "),
    // The keyboard focus is told, and then it goes and comes.
    "\x1b[?1004h",
  ];
  await given(page, web, `${questions.join("")}\x1b[2J\x1b[Hasked`);
  await clocks.advance(100);
  await expect(page.locator("#terminal .xterm-rows")).toContainText("asked");
  const screen = page.locator("#terminal .xterm-screen");
  await screen.click();
  await page.locator("#terminal textarea").blur();
  await screen.click();
  await clocks.advance(100);
  expect(await input(page)).toEqual([]);
  // The control: what the user types does go out.
  await page.keyboard.type("x");
  expect(await input(page)).toEqual(["input x"]);
});
