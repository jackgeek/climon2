// What can be told apart of the page by who sees little contrast (WACC-07 of
// the web monitor acceptance documents; resolution #1141, items 26 to 29).
// The ratio of two colours is that of WCAG 2.2. Each colour is worked out
// from the styles as the browser computes them: what is behind it, with every
// part that is see-through, dimmed or without its colours on the way.
//
// What a panel lies over and nobody can use then is not read, nor the text of
// a session, whose colours are its program's.
import type { Page } from "@playwright/test";

/** What a part of the page shows on what is behind it, the ratio of the two, and the least that it is to have. */
export type Shown = { part: string; ratio: number; least: number };

type Colour = [number, number, number, number];
type Tools = {
  ratio(one: Colour, other: Colour): number;
  read(colour: string): Colour;
  /** What `ink`, which is drawn on `part`, comes to on the page, and what is behind it: the worst of them where that has two colours. `from` is the part that is the first with a ground. */
  drawn(ink: Colour, from: Element | null): [Colour, Colour];
  named(part: Element): string;
  seen(part: Element): boolean;
};
declare global {
  var contrast: Tools;
}

/** Text of the page's own, and a line or a shape that says something. */
const [TEXT, SHAPE] = [4.5, 3];
/** What a user acts on. */
export const CONTROL = "button, input, textarea, [tabindex], [role=option], [role=tab], [role=separator]";

function installs(): void {
  const part = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  const light = ([red, green, blue]: Colour) => 0.2126 * part(red / 255) + 0.7152 * part(green / 255) + 0.0722 * part(blue / 255);
  /** `one`, which may be see-through, over `other`. */
  const over = (one: Colour, other: Colour): Colour => {
    const alpha = one[3] + other[3] * (1 - one[3]);
    const mixed = (at: 0 | 1 | 2) => (alpha === 0 ? 0 : (one[at] * one[3] + other[at] * other[3] * (1 - one[3])) / alpha);
    return [mixed(0), mixed(1), mixed(2), alpha];
  };
  const grey = ([red, green, blue, alpha]: Colour): Colour => {
    const one = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    return [one, one, one, alpha];
  };
  const COLOUR = /rgba?\([^)]*\)/g;
  const ratio = (one: Colour, other: Colour) => {
    const [more, less] = [light(one), light(other)].sort((a, b) => b - a);
    return (more + 0.05) / (less + 0.05);
  };
  const read = (colour: string): Colour => {
    const [red, green, blue, alpha = 1] = (colour.match(/[\d.]+/g) ?? []).map(Number);
    if (!/^rgba?\(/.test(colour)) {
      throw new Error(`a colour that the test cannot read: ${colour}`);
    }
    return [red, green, blue, alpha];
  };
  globalThis.contrast = {
    ratio,
    read,
    drawn(ink, from) {
      let all: [Colour, Colour][] = [[ink, [0, 0, 0, 0]]];
      for (let one = from; one; one = one.parentElement) {
        const { backgroundColor, backgroundImage, opacity, filter } = getComputedStyle(one);
        const ground = read(backgroundColor);
        const grounds = [ground, ...(backgroundImage.match(COLOUR) ?? []).map((colour) => over(read(colour), ground))];
        all = all.flatMap((pair) => grounds.map((ground) => pair.map((colour) => over(colour, ground)) as [Colour, Colour]));
        if (filter === "grayscale(1)") {
          all = all.map((pair) => pair.map(grey) as [Colour, Colour]);
        } else if (filter !== "none") {
          throw new Error(`a filter that the test cannot work out: ${filter}`);
        }
        all = all.map((pair) => pair.map(([red, green, blue, alpha]) => [red, green, blue, alpha * Number(opacity)]) as [Colour, Colour]);
      }
      return all.sort(([one, behind], [other, back]) => ratio(one, behind) - ratio(other, back))[0];
    },
    named(part) {
      const path: string[] = [];
      for (let one: Element | null = part; one && one !== document.body; one = one.parentElement) {
        path.unshift(one.id ? `#${one.id}` : `${one.localName}${[...one.classList].map((name) => `.${name}`).join("")}`);
        if (one.id) {
          break;
        }
      }
      return path.join(" ");
    },
    seen(part) {
      if (part.closest("[inert], .xterm, #load-screen") || !part.checkVisibility({ visibilityProperty: true, opacityProperty: true })) {
        return false;
      }
      // What is for a screen reader alone has one pixel.
      for (let one: Element | null = part; one; one = one.parentElement) {
        if (getComputedStyle(one).clipPath !== "none") {
          return false;
        }
      }
      const { width, height } = part.getBoundingClientRect();
      return width > 0 && height > 0;
    },
  };
}

/** Has `page` able to work its colours out. */
async function able(page: Page): Promise<void> {
  if (!(await page.evaluate(() => "contrast" in globalThis))) {
    await page.evaluate(installs);
  }
}

/** Every text of `page`, and every line and shape by which a control shows where it is and how it stands. */
export async function shown(page: Page): Promise<Shown[]> {
  await able(page);
  return page.evaluate(
    ({ CONTROL, TEXT, SHAPE }) => {
      const { ratio, read, drawn, named, seen } = contrast;
      const all: Shown[] = [];
      const adds = (part: string, ink: Colour, on: Element | null, least: number) => {
        if (ink[3] > 0) {
          all.push({ part, ratio: ratio(...drawn(ink, on)), least });
        }
      };
      for (const part of document.body.querySelectorAll("*")) {
        if (!seen(part)) {
          continue;
        }
        const style = getComputedStyle(part);
        const name = named(part);
        const field = part as HTMLInputElement;
        const says = [...part.childNodes].some((one) => one instanceof Text && one.data.trim());
        if (says || (part.matches("input:not([type=checkbox]), textarea") && field.value)) {
          adds(`${name}: ${part.textContent?.trim().slice(0, 30)}`, read(style.color), part, TEXT);
        }
        if (part.matches(":placeholder-shown")) {
          adds(`${name}, placeholder`, read(getComputedStyle(part, "::placeholder").color), part, TEXT);
        }
        for (const mark of ["::before", "::after"]) {
          const { content, color } = getComputedStyle(part, mark);
          if (/^"\s*[^"\s]/.test(content)) {
            adds(`${name}${mark}`, read(color), part, TEXT);
          }
        }
        if (part.localName === "svg") {
          adds(name, read(style.fill), part, SHAPE);
        }
        if (part.matches("[role=switch]")) {
          const { backgroundColor, backgroundImage } = getComputedStyle(part, "::after");
          const track = read(backgroundColor);
          const knob = read(backgroundImage.match(/rgba?\([^)]*\)/)?.[0] ?? "");
          adds(`${name}, track`, track, part, SHAPE);
          all.push({ part: `${name}, knob`, ratio: ratio(knob, track), least: SHAPE });
        }
        // A line round it, and not one that is under a row.
        const { borderTopWidth, borderLeftWidth, borderTopColor } = style;
        if (part.matches(CONTROL) && !part.matches("[role=dialog]") && [borderTopWidth, borderLeftWidth].every((width) => width !== "0px")) {
          adds(`${name}, frame`, read(borderTopColor), part.parentElement, SHAPE);
        }
        // Each of its bars and rings. The gap between a ring and what it is round is as what is behind.
        for (const [, colour, blur, inset] of style.boxShadow.matchAll(/(rgba?\([^)]*\)) \S+ \S+ (\S+) \S+( inset)?/g)) {
          const on = inset ? part : part.parentElement;
          const [line, behind] = drawn(read(colour), on);
          if (part.matches(CONTROL) && blur === "0px" && `${line}` !== `${behind}`) {
            adds(`${name}, bar`, read(colour), on, SHAPE);
          }
        }
      }
      return all;
    },
    { CONTROL, TEXT, SHAPE },
  );
}

/** What of `page` has too little contrast, each part once. */
export async function faint(page: Page): Promise<string[]> {
  const all = (await shown(page)).filter(({ ratio, least }) => ratio < least);
  return [...new Set(all.map(({ part, ratio }) => `${part} ${ratio.toFixed(2)}`))];
}

/** What shows that the part which has the keyboard has it: its name, and the ratio of its ring to what is beside that, 0 if it has none. */
export async function ringed(page: Page): Promise<Shown> {
  await able(page);
  return page.evaluate((least) => {
    const { ratio, read, drawn, named } = contrast;
    const part = document.activeElement as Element;
    const { outlineStyle, outlineColor, outlineOffset } = getComputedStyle(part);
    const on = Number.parseFloat(outlineOffset) < 0 ? part : part.parentElement;
    return { part: named(part), ratio: outlineStyle === "none" ? 0 : ratio(...drawn(read(outlineColor), on)), least };
  }, SHAPE);
}
