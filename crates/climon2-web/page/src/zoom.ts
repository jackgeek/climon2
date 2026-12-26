// Which device is a phone, and whether two fingers zoom the page, or a second
// tap or a field that takes the keyboard does (user story 103). On a phone
// the page that was zoomed by accident hangs off the screen, so there they do
// only where the preference `phone_zoom` is on. Every other device zooms as
// it always does.

/**
 * A screen with no side shorter than 600 pixels, which no phone has and a
 * tablet has. It says what the device is, so it stays the same whatever width
 * the user has the wide layout from.
 */
export const LARGE = "(min-device-width: 600px) and (min-device-height: 600px)";

/** What the browser says of the device and of the page's window. */
export type Device = {
  /** It is used by a finger first. */
  touch: boolean;
  /** The window is at least as wide as the wide layout. */
  wide: boolean;
  /** The screen is `LARGE`. */
  large: boolean;
};

/**
 * Whether the page has the wide layout. A phone that is held on its side is
 * wide enough for it, but too low: it is a phone still.
 */
export function widely({ touch, wide, large }: Device): boolean {
  return wide && (large || !touch);
}

/** Whether the page may be zoomed on a device that is a `touch` device or not, and in the wide layout or not. */
export function zooms(touch: boolean, wide: boolean, wanted: boolean): boolean {
  return wanted || !touch || wide;
}
