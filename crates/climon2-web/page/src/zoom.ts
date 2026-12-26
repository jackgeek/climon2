// Whether two fingers zoom the page, or a second tap or a field that takes
// the keyboard does (user story 103). On a phone the page that was zoomed by
// accident hangs off the screen, so there they do only where the preference
// `phone_zoom` is on. Every other device zooms as it always does.

/** The window's size, in CSS pixels. */
export type Size = { width: number; height: number };

/**
 * Whether the page may be zoomed on a device that is a `touch` device or
 * not. A phone is a touch device whose shorter side is less than `wide`, the
 * width of the wide layout: held on its side it is one still.
 */
export function zooms(touch: boolean, { width, height }: Size, wide: number, wanted: boolean): boolean {
  return wanted || !touch || Math.min(width, height) >= wide;
}
