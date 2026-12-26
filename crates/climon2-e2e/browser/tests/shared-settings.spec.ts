// WCMD-10 at the Page layer (#1392): the settings of `config.toml` that the
// web view shares with the TUI, and those of the TUI's alone, each read by a
// real web monitor from its configuration file. The largest copy is
// WCLIP-05's.
import { drawing, shows } from "../drawn";
import { expect, test } from "../harness";
import { signedIn } from "../pairing";
import { shown } from "../shown";

test.describe("with the shared settings", () => {
  test.use({
    settings: [
      'client.escape_prefix = "Ctrl+G"',
      'client.take_control_key = "Y"',
      'tui.keys.mode = "prefixed"',
      "tui.show_key_hints = false",
      'web.header.items = [{ item = "key_mode" }, { item = "palette_hint" }]',
    ],
  });

  test("WCMD-10: the prefix, the key mode, the take-control key and the key hints are the configuration's @all", async ({ page, context, web, clocks, used }) => {
    const program = await shown(page, web, clocks, used);
    await expect(page.locator("#key_mode")).toHaveText("Prefixed");
    // Nothing names a key, though the user's list asks for the hint.
    await expect(page.locator("#header-items .palette_hint")).toBeHidden();

    // The default prefix is a key like any other now, and so is a command's alone.
    await page.keyboard.press("Control+5");
    await page.keyboard.press("Control+s");
    await program.gets("\x1d\x13");
    await page.keyboard.press("Control+g");
    await expect(page.locator("#prefix")).toHaveText("Prefixed · prefix…");
    await page.keyboard.press("Control+s");
    await expect(page.locator("#sidebar :focus")).toHaveCount(1);
    await page.keyboard.press("Escape");
    await expect(page.locator("#terminal :focus")).toHaveCount(1);

    // A second page takes the session.
    const other = await context.newPage();
    await other.goto(web.address);
    await signedIn(other);
    await shows(other, clocks, "ready");
    const screen = page.locator("#take-control");
    const stands = (there: boolean) =>
      drawing(clocks, "the take control screen", async () => (await screen.isVisible()) === there || undefined);
    await stands(true);
    await page.bringToFront();
    await expect(page.locator("#take-control-button")).toBeEnabled();
    await page.keyboard.press("t");
    // A press asks at once, and the button waits for the answer.
    await expect(page.locator("#take-control-button")).toBeEnabled();
    await expect(screen).toBeVisible();
    await page.keyboard.press("y");
    await stands(false);
    await shows(page, clocks, "ready");
    await page.keyboard.type("a");
    await program.gets("\x1d\x13a");
  });
});

test.describe("with settings of the TUI's alone", () => {
  test.use({
    settings: [
      "tui.animations = false",
      'tui.color = "never"',
      "tui.chrome_dimensions.session_drawer.small.width = 60",
      'tui.status_bar.items = [{ item = "error" }]',
      'tui.theme.status.idle = { color = "#123456" }',
      'web.header.items = [{ item = "label" }, { item = "status" }, { item = "control" }, { item = "key_mode" }, { item = "palette_hint" }]',
    ],
  });

  test("WCMD-10: the web view is as it is without them @all", async ({ page, web, clocks, used }) => {
    await shown(page, web, clocks, used);
    // Key hints are on unless a setting says otherwise.
    await expect(page.locator("#header-items .palette_hint")).toHaveText("Ctrl+P: Commands");
    // The header's own items, and the sidebar's own default width.
    for (const id of ["label", "status", "control", "key_mode"]) {
      await expect(page.locator(`#header-items #${id}`)).toBeVisible();
    }
    await expect(page.locator("#key_mode")).toHaveText("Direct");
    expect(await page.locator("#sidebar").evaluate((sidebar) => sidebar.getBoundingClientRect().width)).toBe(250);
    await expect(page.locator("#status .status")).not.toHaveCSS("color", "rgb(18, 52, 86)");
  });
});
