import { Choices } from "../src/choices";
import type { Preferences } from "../src/messages";

/** The preferences of a user who chose nothing but `chosen`. */
export function preferences(chosen: Partial<Preferences> = {}): Preferences {
  return {
    type: "preferences",
    key_mode: "direct",
    sidebar: "expanded",
    sidebar_width: 250,
    annotations_height: 240,
    drawers_hidden: false,
    font_size_wide: 13,
    font_size_phone: 12,
    key_row: ["sessions.large", "web.settings"],
    bell: false,
    first_run_hint_shown: false,
    strip_decorations: true,
    screen_reader_mode: false,
    minimum_contrast: false,
    phone_zoom: false,
    ...chosen,
  };
}

/** The choices of that user, and what was asked of the web monitor since that was last read. */
export function choices(chosen: Partial<Preferences> = {}) {
  const asked: [string, unknown][] = [];
  let id = 0;
  const made = new Choices(preferences(chosen), ({ name, value }) => {
    asked.push([name, value]);
    id += 1;
    return id;
  });
  return { choices: made, asked: () => asked.splice(0) };
}
