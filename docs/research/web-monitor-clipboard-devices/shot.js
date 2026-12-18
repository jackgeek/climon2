const { chromium } = require('playwright'); const { execFileSync } = require('child_process');
const http = require('http'), fs = require('fs');
http.createServer((q, a) => { a.writeHead(200, { 'content-type': 'text/html' }); a.end('<button id=go style="font-size:40px">Copy</button><script>window.r=null;go.onclick=()=>setTimeout(()=>navigator.clipboard.writeText("late").then(()=>r={ok:true},e=>r={name:e.name,message:e.message}),6000)</script>'); }).listen(7714, '127.0.0.1');
(async () => { const env = { ...process.env, DISPLAY: ':77' }; delete env.WAYLAND_DISPLAY; delete env.LD_LIBRARY_PATH;
  const b = await chromium.launch({ headless: false, env, args: ['--ozone-platform=x11'] }); const p = await (await b.newContext()).newPage(); await p.goto('http://localhost:7714/'); await p.click('#go');
  await new Promise(r => setTimeout(r, 9000)); execFileSync('import', ['-display', ':77', '-window', 'root', process.env.S + '/pw/prompt.png']);
  await new Promise(r => setTimeout(r, 60000)); console.log('after 69 s:', JSON.stringify(await p.evaluate(() => window.r))); await b.close(); process.exit(0); })();
