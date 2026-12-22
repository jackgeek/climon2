import { readFile } from "node:fs/promises";

export const text: Promise<string> = readFile("a"); // fault: TS2322
