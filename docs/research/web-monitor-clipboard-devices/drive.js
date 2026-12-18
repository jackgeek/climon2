// node drive.js <chromium|firefox|webkit> <display> <port> [quick]
const { chromium, firefox, webkit } = require('playwright');
const http = require('http'), fs = require('fs'), { execFileSync, spawn } = require('child_process');
const [engineName, display, port, mode] = process.argv.slice(2);
const S = process.env.S;
const xenv = { ...process.env, DISPLAY: display, LD_LIBRARY_PATH: S + '/root/usr/lib' }; delete xenv.WAYLAND_DISPLAY;
function make(n) { let s = '', i = 0; const parts = []; let len = 0; while (len < n) { const l = String(i++).padStart(9, '0') + ' climon2 clipboard trial line\n'; parts.push(l); len += l.length; } return parts.join('').slice(0, n); }
const page_html = fs.readFileSync(__dirname + '/page.html');
http.createServer((q, a) => {
  const u = new URL(q.url, 'http://localhost');
  if (u.pathname === '/') { a.writeHead(200, { 'content-type': 'text/html' }); return a.end(page_html); }
  if (u.pathname === '/text') { const d = u.searchParams.get('delay'); if (d === 'never') return; return setTimeout(() => { a.writeHead(200, { 'content-type': 'text/plain' }); a.end(make(+u.searchParams.get('size'))); }, d * 1000); }
  a.writeHead(404); a.end();
}).listen(+port, '127.0.0.1');
function sentinel() { try { execFileSync('pkill', ['-f', `xclip -d ${display} -selection clipboard -i`]); } catch {} const c = spawn(S + '/root/usr/bin/xclip', ['-d', display, '-selection', 'clipboard', '-i'], { env: xenv, stdio: ['pipe', 'ignore', 'ignore'] }); c.stdin.end('sentinel'); }
function clip() { try { return execFileSync(S + '/root/usr/bin/xclip', ['-d', display, '-selection', 'clipboard', '-o'], { env: xenv, timeout: 15000, maxBuffer: 1 << 26 }).toString(); } catch (e) { return '<<unreadable: ' + (e.code || e.status) + '>>'; } }
function judge(got, size) { const want = make(size); if (got === want) return 'whole text'; if (got === 'sentinel') return 'unchanged'; if (got.length && want.startsWith(got)) return 'CUT to ' + got.length; return 'OTHER ' + got.length + ' ' + JSON.stringify(got.slice(0, 30)); }
const sleep = ms => new Promise(r => setTimeout(r, ms));
(async () => {
  const type = { chromium, firefox, webkit }[engineName];
  const env = { ...process.env, DISPLAY: display }; delete env.WAYLAND_DISPLAY; delete env.LD_LIBRARY_PATH;
  const browser = await type.launch({ headless: false, env, args: engineName === 'chromium' ? ['--ozone-platform=x11'] : [] });
  console.log(JSON.stringify({ engine: engineName, version: browser.version() }));
  async function open() { const ctx = await browser.newContext(); const page = await ctx.newPage(); await page.goto(`http://localhost:${port}/`); try { execFileSync('python3', [S + '/term/focus.py'], { env: xenv }); } catch {} await page.bringToFront(); return { ctx, page }; }
  async function gesture(page, g) { if (g === 'click') await page.click('#go'); else await page.keyboard.press('c'); }
  async function wait(page, slot, ms) { const end = Date.now() + ms; while (Date.now() < end) { const r = await page.evaluate(s => window[s], slot); if (r) return r; await sleep(250); } return { pending: true, waitedMs: ms }; }
  const quiet = mode === 'late' || mode === 'items';
  const forms = mode === 'items' ? ['item-blob', 'item-string'] : mode === 'late' ? ['writeText-late'] : ['item-blob', 'item-string', 'writeText-late'];
  const delays = mode === 'quick' ? [1] : mode === 'items' ? [6, 30] : mode === 'late' ? [1, 4, 6, 30] : [1, 6, 30];
  const sizes = mode === 'quick' ? [1024] : [1024, 1048576];
  const gestures = mode === 'quick' ? ['click'] : ['click', 'key'];
  for (const form of forms) for (const delay of delays) for (const size of sizes) for (const g of gestures) {
    const { ctx, page } = await open(); sentinel(); await sleep(300);
    await page.evaluate(p => { window.plan = p; }, { form, size, delay });
    await gesture(page, g);
    let r; if (quiet) { await sleep(delay * 1000 + 12000); r = (await page.evaluate(() => window.result)) || { pending: true, waitedMs: delay * 1000 + 12000 }; } else r = await wait(page, 'result', delay * 1000 + 20000);
    await sleep(500);
    console.log(JSON.stringify({ engine: engineName, form, delay, size, gesture: g, ...r, clipboard: judge(clip(), size) }));
    await ctx.close();
  }
  if (mode !== 'quick' && mode !== 'late') {
    // a promise the page rejects after 3 s
    { const { ctx, page } = await open(); sentinel(); await sleep(300);
      await page.evaluate(p => { window.plan = p; }, { form: 'item-reject', size: 1024, delay: 3 }); await gesture(page, 'click');
      let r; if (quiet) { await sleep(8000); r = (await page.evaluate(() => window.result)) || { pending: true }; } else r = await wait(page, 'result', 20000); console.log(JSON.stringify({ engine: engineName, form: 'item-reject', delay: 3, ...r, clipboard: judge(clip(), 1024) })); await ctx.close(); }
    // text that never arrives: watch 5 minutes, then a second, ordinary write
    { const { ctx, page } = await open(); sentinel(); await sleep(300);
      await page.evaluate(p => { window.plan = p; }, { form: 'item-blob', size: 1024, delay: 'never' }); await gesture(page, 'click');
      let r; if (quiet) { await sleep(300000); r = (await page.evaluate(() => window.result)) || { pending: true, waitedMs: 300000 }; } else r = await wait(page, 'result', 300000);
      console.log(JSON.stringify({ engine: engineName, form: 'item-blob', delay: 'never', phase: 'after 300 s', ...r, clipboard: judge(clip(), 2048) }));
      await page.evaluate(p => { window.plan = p; }, { form: 'item-blob', size: 2048, delay: 1, slot: 'second' }); await gesture(page, 'click');
      let r2; if (quiet) { await sleep(8000); r2 = (await page.evaluate(() => window.second)) || { pending: true }; } else r2 = await wait(page, 'second', 20000); await sleep(500);
      const r1 = await page.evaluate(() => window.result);
      console.log(JSON.stringify({ engine: engineName, form: 'item-blob', delay: 'never', phase: 'second write made', second: r2, firstNow: r1 || 'still pending', clipboard: judge(clip(), 2048) }));
      await ctx.close(); }
  }
  await browser.close(); process.exit(0);
})().catch(e => { console.log(JSON.stringify({ engine: engineName, fatal: String(e).slice(0, 600) })); process.exit(1); });
