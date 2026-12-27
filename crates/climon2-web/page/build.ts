// Builds the web monitor's page (ADR 0021). The build of climon2-web runs
// this with the pinned Bun, in a copy of this folder whose packages it has
// just installed from the lockfile:
//
//   bun build.ts --pins <pins/xterm.txt> --out <folder>
//
// It writes into the folder:
//
//   site/          every file the web monitor serves, each at its path, and
//                  beside a text file its Brotli (.br) and gzip (.gz) copies.
//                  The document states the integrity hash of the script and
//                  of the stylesheet. The notification worker is a file of
//                  its own, at one fixed path, with nothing of the script in
//                  it
//   files.txt      the served paths, one a line; the document is `/`
//   build.txt      the build: a hash of the served files
//   inputs.txt     every file that went into the script and the stylesheet
//   maps/          the source maps of the script and of the notification
//                  worker, which are never served
//
// The same sources give the same bytes wherever and whenever it runs.
import { createHash } from "node:crypto";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { basename, dirname, extname, join } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

/** Files served as they are, under `/assets/` with a content hash. */
const STATIC = [
  "src/fonts/JetBrainsMono-Regular.woff2",
  "src/fonts/JetBrainsMono-Bold.woff2",
  "src/icons/icon-192.png",
  "src/icons/icon-512.png",
  "src/icons/logo.png",
];
/** The one path that the notification worker is served at. Its folder holds nothing else. */
export const WORKER = "/notify/worker.js";
/** The served files that are text, which get compressed copies. */
const TEXT = [".html", ".js", ".css", ".webmanifest"];
/** Where the document states the build. */
const BUILD_SLOT = "{{build}}";
/** How many hexadecimal digits of a SHA-256 name a file or the build. */
const HASH_DIGITS = 16;
/** A reference to a file under `/assets/` by its plain name. */
const REFERENCE = /\/assets\/([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)/g;

type Bytes = Uint8Array;
/** What a bundle came to: its bytes, its source map and what went into it. */
type Bundle = { bytes: Bytes; map?: Bytes; inputs: string[] };
/** A served path and its bytes. */
type Served = Map<string, Bytes>;
/** The hashed path of each `/assets/` file, by its plain name. */
type Names = Map<string, string>;

const encoder = new TextEncoder();

export function sha256(bytes: Bytes): string {
  return createHash("sha256").update(bytes).digest("hex");
}

/** `main.js` with hash `0123…` is served as `/assets/main.0123….js`. */
export function hashedPath(name: string, bytes: Bytes): string {
  const extension = extname(name);
  const stem = name.slice(0, name.length - extension.length);
  return `/assets/${stem}.${sha256(bytes).slice(0, HASH_DIGITS)}${extension}`;
}

/**
 * `text` with each reference to a plain name under `/assets/` replaced by
 * that file's hashed path. A reference to a file the build does not serve
 * fails the build.
 */
export function linked(text: string, names: Names): string {
  return text.replace(REFERENCE, (reference, name: string) => {
    const path = names.get(name);
    if (path === undefined) {
      throw new Error(`${reference} names no file of the page`);
    }
    return path;
  });
}

/** The integrity hash of `bytes`, as a document states it: SHA-384 in base64. */
export function integrity(bytes: Bytes): string {
  return `sha384-${createHash("sha384").update(bytes).digest("base64")}`;
}

/**
 * `document` with the integrity hash of each of `files`, a served path to
 * its bytes, stated wherever the document names that path, so that a
 * browser refuses any other bytes there. A document that does not load one
 * of them fails the build.
 */
export function vouched(document: string, files: Served): string {
  let stated = document;
  for (const [path, bytes] of files) {
    const named = `"${path}"`;
    if (!stated.includes(named)) {
      throw new Error(`src/index.html does not load ${path.replace(/\.[0-9a-f]+(\.\w+)$/, "$1")}`);
    }
    stated = stated.replaceAll(named, `${named} integrity="${integrity(bytes)}"`);
  }
  return stated;
}

/** The pinned files of `pins/xterm.txt`: path below node_modules to hash. */
export function pinned(text: string): Map<string, string> {
  const files = new Map<string, string>();
  for (const line of text.split("\n").map((line) => line.trim())) {
    if (line === "" || line.startsWith("#")) {
      continue;
    }
    const [key, path, hash, ...rest] = line.split(" ");
    if (key !== "file" || !path || !/^[0-9a-f]{64}$/.test(hash ?? "") || rest.length > 0) {
      throw new Error(`pin line is not "file <path> <SHA-256>": ${line}`);
    }
    files.set(path, hash as string);
  }
  return files;
}

/**
 * Fails unless `input`, a file that went into a bundle, is the page's own
 * source or a pinned file of a package with exactly its pinned bytes.
 */
export function vouch(input: string, bytes: Bytes, pins: Map<string, string>): void {
  if (input.startsWith("src/")) {
    return;
  }
  const hash = pins.get(input.replace(/^node_modules\//, ""));
  if (!input.startsWith("node_modules/") || hash === undefined) {
    throw new Error(`${input} is neither the page's own source nor a pinned file`);
  }
  if (sha256(bytes) !== hash) {
    throw new Error(`${input} is not the pinned file: SHA-256 ${sha256(bytes)}, pinned ${hash}`);
  }
}

/** The build: a hash of every served path and its bytes, in path order. */
export function buildOf(served: Served): string {
  const hash = createHash("sha256");
  for (const path of [...served.keys()].sort()) {
    const bytes = served.get(path) as Bytes;
    hash.update(`${path}\n${bytes.length}\n`).update(bytes);
  }
  return hash.digest("hex").slice(0, HASH_DIGITS);
}

/** The comment that heads the script and the stylesheet. */
function notice(licences: string[]): string {
  const lines = [
    "climon2's web view: https://github.com/jackgeek/climon2",
    "",
    "It includes xterm.js, its fit addon and its unicode11 addon, unmodified,",
    "under the licences below. xterm.js includes parts of Visual Studio Code,",
    "Copyright (c) Microsoft Corporation, under the MIT License. The terminal's",
    "font is",
    "JetBrains Mono, Copyright 2020 The JetBrains Mono Project Authors",
    "(https://github.com/JetBrains/JetBrainsMono), under the SIL Open Font",
    "License, Version 1.1: https://openfontlicense.org",
    "The page's icons are Fluent UI System Icons, under the last licence below.",
    ...licences.flatMap((licence) => ["", ...licence.trimEnd().split("\n")]),
  ];
  return `/*!\n${lines.map((line) => ` * ${line}`.trimEnd()).join("\n")}\n */\n`;
}

/**
 * One package's name, version and licence, as its own files state them.
 * The licence goes into the page, so it must be the pinned file.
 */
async function licence(name: string, pins: Map<string, string>): Promise<string> {
  const folder = `node_modules/${name}`;
  const { version } = JSON.parse(await readFile(join(folder, "package.json"), "utf8"));
  const text = await readFile(join(folder, "LICENSE"));
  vouch(`${folder}/LICENSE`, text, pins);
  return `${name} ${version}\n\n${new TextDecoder().decode(text)}`;
}

/** The comment that heads the notification worker, which holds climon2's own code alone. */
const WORKER_NOTICE = "/*! climon2's notification worker: https://github.com/jackgeek/climon2 */\n";

/**
 * Bundles `entry` and everything it imports into one minified file: a
 * module, or with `format` a script that is none, as a worker is.
 */
async function bundle(entry: string, banner: string, format: "esm" | "iife" = "esm"): Promise<Bundle> {
  const script = entry.endsWith(".ts");
  const built = await Bun.build({
    entrypoints: [entry],
    target: "browser",
    format,
    minify: true,
    sourcemap: script ? "external" : "none",
    banner: script ? banner : undefined,
    // The stylesheet names fonts by their served paths, which are no files.
    external: script ? [] : ["/assets/*"],
    metafile: true,
  });
  const [output, ...others] = built.outputs.filter((output) => output.kind !== "sourcemap");
  if (!output || others.length > 0 || !built.metafile) {
    throw new Error(`${entry} did not come to one file`);
  }
  const map = built.outputs.find((output) => output.kind === "sourcemap");
  const body = new Uint8Array(await output.arrayBuffer());
  return {
    bytes: script ? body : concat(encoder.encode(banner), body),
    map: map && new Uint8Array(await map.arrayBuffer()),
    inputs: Object.keys(built.metafile.inputs),
  };
}

function concat(first: Bytes, second: Bytes): Bytes {
  const whole = new Uint8Array(first.length + second.length);
  whole.set(first);
  whole.set(second, first.length);
  return whole;
}

/** The value that follows `--name` on the command line. */
function argument(name: string): string {
  const value = Bun.argv[Bun.argv.indexOf(`--${name}`) + 1];
  if (!Bun.argv.includes(`--${name}`) || value === undefined) {
    throw new Error(`usage: bun build.ts --pins <pins/xterm.txt> --out <folder>`);
  }
  return value;
}

async function write(path: string, bytes: Bytes | string): Promise<void> {
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, bytes);
}

/**
 * The gzip copy of `bytes`. Its header names the system that made it, in the
 * byte at 9 (RFC 1952). Each system's Bun writes its own number there, so it
 * is set to that of Unix: the page is the same wherever it is built.
 */
function gzipped(bytes: Bytes): Bytes {
  const copy = new Uint8Array(gzipSync(bytes, { level: 9 }));
  copy[9] = 3;
  return copy;
}

/** Writes a served file and, for a text file, its compressed copies. */
async function serve(site: string, path: string, bytes: Bytes): Promise<void> {
  const file = join(site, path === "/" ? "index.html" : path);
  await write(file, bytes);
  if (TEXT.includes(extname(file))) {
    const quality = { [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY };
    await write(`${file}.br`, brotliCompressSync(bytes, { params: quality }));
    await write(`${file}.gz`, gzipped(bytes));
  }
}

async function main(): Promise<void> {
  const pins = pinned(await readFile(argument("pins"), "utf8"));
  const out = argument("out");
  process.chdir(import.meta.dir);

  const icons = await readFile("src/icons/fluent.LICENSE.txt", "utf8");
  const banner = notice([
    await licence("@xterm/xterm", pins),
    await licence("@xterm/addon-fit", pins),
    await licence("@xterm/addon-unicode11", pins),
    `Fluent UI System Icons\n\n${icons}`,
  ]);
  const script = await bundle("src/main.ts", banner);
  const sheet = await bundle("src/main.css", banner);
  const worker = await bundle("src/worker.ts", WORKER_NOTICE, "iife");
  const inputs = [...new Set([...script.inputs, ...sheet.inputs, ...worker.inputs])].sort();
  for (const input of inputs) {
    vouch(input, await readFile(input), pins);
  }

  const served: Served = new Map();
  const names: Names = new Map();
  const asset = (name: string, bytes: Bytes) => {
    names.set(name, hashedPath(name, bytes));
    served.set(hashedPath(name, bytes), bytes);
  };
  const text = async (source: string) => encoder.encode(linked(await readFile(source, "utf8"), names));
  for (const source of STATIC) {
    asset(basename(source), await readFile(source));
  }
  // The two files that the document vouches for.
  const code: Served = new Map();
  for (const [name, bytes] of [
    ["main.js", script.bytes],
    ["main.css", encoder.encode(linked(new TextDecoder().decode(sheet.bytes), names))],
  ] as const) {
    asset(name, bytes);
    code.set(hashedPath(name, bytes), bytes);
  }
  served.set("/manifest.webmanifest", await text("src/manifest.webmanifest"));
  served.set(WORKER, worker.bytes);
  // The build is a hash of the document as written here, before it states
  // the build itself.
  const document = vouched(new TextDecoder().decode(await text("src/index.html")), code);
  if (!document.includes(BUILD_SLOT)) {
    throw new Error(`src/index.html has no ${BUILD_SLOT}`);
  }
  served.set("/", encoder.encode(document));
  const build = buildOf(served);
  served.set("/", encoder.encode(document.replaceAll(BUILD_SLOT, build)));

  // Only what an earlier run left of the served files: a file the page no
  // longer has must not stay served.
  await rm(join(out, "site"), { recursive: true, force: true });
  const paths = [...served.keys()].sort();
  for (const path of paths) {
    await serve(join(out, "site"), path, served.get(path) as Bytes);
  }
  await write(join(out, "files.txt"), `${paths.join("\n")}\n`);
  await write(join(out, "build.txt"), `${build}\n`);
  await write(join(out, "inputs.txt"), `${inputs.join("\n")}\n`);
  for (const [name, { map }] of [
    ["main.js.map", script],
    ["worker.js.map", worker],
  ] as const) {
    if (map) {
      await write(join(out, "maps", name), map);
    }
  }
}

if (import.meta.main) {
  await main();
}
