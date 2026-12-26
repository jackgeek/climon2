// What a page still holds: in its document, and in the memory of its
// script. The document is read in every browser. The memory is read where a
// browser lets a test ask for it, which is Chromium, through its DevTools
// protocol: every string that is alive after a garbage collection, and
// every array of numbers, in which a terminal keeps its cells and what it
// read last.
//
// No text that is looked for is ever given to the page: it would be found
// there. The document is searched here, and the arrays are given numbers.
import type { CDPSession, Page } from "@playwright/test";

/**
 * Everything of the document of `page` that is text, hidden or not: its
 * markup with every attribute, what each field holds, and its title.
 */
export function documentText(page: Page): Promise<string> {
  return page.evaluate(() => {
    const fields = [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("input, textarea")];
    return [document.documentElement.outerHTML, document.title, ...fields.map((field) => field.value)].join("\n");
  });
}

/** Which of `texts` the document of `page` holds anywhere. */
export async function written(page: Page, texts: readonly string[]): Promise<string[]> {
  const all = await documentText(page);
  return texts.filter((text) => all.includes(text));
}

/** Every string that is alive in the memory of the page of `session`. A string that the script joined from parts may be there in its parts alone. */
async function strings(session: CDPSession): Promise<string[]> {
  const chunks: string[] = [];
  const take = ({ chunk }: { chunk: string }) => void chunks.push(chunk);
  session.on("HeapProfiler.addHeapSnapshotChunk", take);
  await session.send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
  session.off("HeapProfiler.addHeapSnapshotChunk", take);
  return JSON.parse(chunks.join("")).strings;
}

/**
 * Which of `texts`, by their place in the list, the arrays of numbers of
 * the page of `session` hold: as bytes, as characters one after the other,
 * or as the characters of a terminal's cells, each the first of three
 * numbers. The browser does not list such arrays by themselves, so they are
 * found through what holds them: every object that is alive, each of whose
 * own values is looked at, and each thing that a map or a set holds. An
 * array that only a function holds in its scope is not found.
 */
async function inArrays(session: CDPSession, texts: readonly string[]): Promise<number[]> {
  const sought = texts.map((text) => Array.from(text, (letter) => letter.codePointAt(0) as number));
  const { result: prototype } = await session.send("Runtime.evaluate", { expression: "Object.prototype" });
  const { objects } = await session.send("Runtime.queryObjects", { prototypeObjectId: prototype.objectId as string });
  const { result, exceptionDetails } = await session.send("Runtime.callFunctionOn", {
    objectId: objects.objectId as string,
    returnByValue: true,
    arguments: [{ value: sought }],
    functionDeclaration: `function (sought) {
      const arrays = new Set();
      const take = (value) => {
        try {
          if (value instanceof ArrayBuffer) {
            arrays.add(new Uint8Array(value));
          } else if (ArrayBuffer.isView(value) && !(value instanceof DataView)) {
            arrays.add(value);
          }
        } catch {
          // A buffer that was given away holds nothing.
        }
      };
      for (const object of this) {
        try {
          for (const name of Object.getOwnPropertyNames(object)) {
            take(Object.getOwnPropertyDescriptor(object, name).value);
          }
          if (object instanceof Map || object instanceof Set) {
            for (const [key, value] of object.entries()) {
              take(key);
              take(value);
            }
          }
        } catch {
          // An object that cannot be read holds nothing that the page's script could read.
        }
      }
      const holds = (numbers, text, step) => {
        for (let from = 0; from + (text.length - 1) * step < numbers.length; from += 1) {
          let at = 0;
          while (at < text.length && (numbers[from + at * step] & 0x1fffff) === text[at]) {
            at += 1;
          }
          if (at === text.length) {
            return true;
          }
        }
        return false;
      };
      const all = [...arrays];
      const found = [];
      sought.forEach((text, place) => {
        if (all.some((numbers) => holds(numbers, text, 1) || holds(numbers, text, 3))) {
          found.push(place);
        }
      });
      return { found, arrays: all.length };
    }`,
  });
  if (exceptionDetails) {
    throw new Error(`the page's memory could not be read: ${exceptionDetails.text}`);
  }
  return (result.value as { found: number[] }).found;
}

/**
 * Which of `texts` the script of `page` still holds in its memory, after a
 * garbage collection. Each is plain ASCII. Chromium alone can be asked.
 */
export async function remembered(page: Page, texts: readonly string[]): Promise<string[]> {
  const session = await page.context().newCDPSession(page);
  await session.send("HeapProfiler.collectGarbage");
  const alive = await strings(session);
  const found = new Set(texts.filter((text) => alive.some((one) => one.includes(text))));
  for (const place of await inArrays(session, texts)) {
    found.add(texts[place]);
  }
  await session.detach();
  return texts.filter((text) => found.has(text));
}
