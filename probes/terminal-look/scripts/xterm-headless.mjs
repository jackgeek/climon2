// Feeds a dry run of the probe to xterm.js's headless build, the terminal
// core VS Code's integrated terminal draws with, and records the title at
// each mark, every reply xterm.js sends, and the colours its cells keep.
// The headless build has no renderer, theme or clipboard, so it shows the
// core's behaviour only: not VS Code's, and not through ConPTY.
//
// Usage, from probes/terminal-look after cargo build --release and npm ci:
//   node scripts/xterm-headless.mjs
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import xterm from '@xterm/headless';

const here = new URL('..', import.meta.url).pathname;
const version = JSON.parse(readFileSync(join(here, 'node_modules/@xterm/headless/package.json'))).version;
const out = join(here, 'results', `linux-xterm-headless-${version}.jsonl`);
const scratch = mkdtempSync(join(tmpdir(), 'c2probe-'));
const run = spawnSync(join(here, 'target/release/probe'),
  ['--out', join(scratch, 'dry.jsonl'), '--hold', '0', 'queries', 'colours', 'glyphs', 'title'],
  { stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1 << 24 });
rmSync(scratch, { recursive: true });

const records = [{ sampler: 'xterm-headless', xterm: version, node: process.version }];
const bytes = run.stdout.toString('utf8');

// VS Code's own windowOptions (xtermTerminal.ts), then the title stack
// turned on, to tell "the core lacks it" from "VS Code leaves it off".
const variants = {
  'vscode-window-options': { getWinSizePixels: true, getCellSizePixels: true, getWinSizeChars: true },
  'title-stack-allowed': { pushTitle: true, popTitle: true },
};
for (const [variant, windowOptions] of Object.entries(variants)) {
  const term = new xterm.Terminal({ cols: 100, rows: 30, allowProposedApi: true, windowOptions });
  let title = null;
  const titles = [];
  term.onTitleChange((t) => { title = t; titles.push(t); });
  const replies = [];
  term.onData((d) => replies.push(d.replace(/\x1b/g, '\\e').replace(/\x07/g, '\\a')));
  const write = (s) => new Promise((done) => term.write(s, done));
  const cell = (row, col) => {
    const c = term.buffer.active.getLine(row)?.getCell(col);
    if (!c) return null;
    const rgb = (v) => v.toString(16).padStart(6, '0');
    return {
      char: c.getChars(),
      fg: c.isFgRGB() ? rgb(c.getFgColor()) : `mode ${c.getFgColorMode()} ${c.getFgColor()}`,
      bg: c.isBgRGB() ? rgb(c.getBgColor()) : `mode ${c.getBgColorMode()} ${c.getBgColor()}`,
    };
  };
  await write('\x1b]2;c2probe original title\x07');
  const parts = bytes.split(/\x1b\]9999;c2probe-mark=([^\x07]*)\x07/);
  for (let i = 0; i < parts.length; i += 2) {
    await write(parts[i]);
    const mark = parts[i + 1];
    if (mark === undefined) break;
    const r = { variant, mark, title };
    if (variant !== 'vscode-window-options' && !mark.startsWith('title')) continue;
    if (mark === 'colours') r.cells = [2, 3, 4, 5, 6, 7, 8].map((row) => [cell(row, 14), cell(row, 46)]);
    if (mark === 'glyphs') r.cells = [cell(2, 2), cell(3, 2), cell(6, 2), cell(2, 19), cell(9, 2), cell(9, 16)];
    records.push(r);
  }
  records.push({ variant, replies, titles });
}
writeFileSync(out, records.map((r) => JSON.stringify(r)).join('\n') + '\n');
console.log(`wrote ${out}`);
