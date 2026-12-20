// Opens the built site in a real browser (T1063; "Checking the built site" in
// index.md) and fails on:
//   - an internal link or asset that does not exist (a 404 from build/);
//   - a request to a host outside ALLOWED_HOSTS (nothing outside is fetched:
//     an allowed request is answered empty, a disallowed one fails);
//   - a target="_blank" link without rel="noopener";
//   - sideways scrolling of the home, install, features and FAQ pages at
//     320, 390 and 1440 px wide;
//   - an error in the console (a console.error, an uncaught exception, or a
//     load error the browser logs).
//
//   node scripts/check-site.js [DIR]     (default build/)
//   node scripts/check-site.js --self-test
//
// Needs Chrome or Chromium: $CHROME, else the usual install paths; with none
// it says so and exits 0 (skipped, not passed). No dependency: it serves DIR
// with node:http and drives the browser over the DevTools protocol with
// Node's own WebSocket.
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync, mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

/// Hosts a page may request (beyond the local server). Read from the build:
/// the pages link to many more, but load nothing from outside.
export const ALLOWED_HOSTS = ['github.com', 'vixide.github.io', 'schema.org', 'crates.io', 'docs.rs'];
/// Pages that must not scroll sideways, and the widths they are tried at.
export const NARROW_PAGES = ['/', '/install/', '/features/', '/faq/'];
export const WIDTHS = [320, 390, 1440];

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.gif': 'image/gif', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.woff2': 'font/woff2', '.txt': 'text/plain', '.xml': 'application/xml', '.ico': 'image/x-icon' };

/// The Chrome to use, or null.
export function findChrome(env = process.env) {
  const candidates = [
    env.CHROME,
    '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    '/Applications/Chromium.app/Contents/MacOS/Chromium',
    '/usr/bin/google-chrome',
    '/usr/bin/google-chrome-stable',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
  ];
  return candidates.find((p) => p && existsSync(p)) ?? null;
}

/// Serve dir; resolves {port, missing, close}. `missing` collects 404 paths.
function serve(dir) {
  const missing = new Set();
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    let file = normalize(join(dir, path));
    if (!file.startsWith(normalize(dir))) {
      res.writeHead(403).end();
      return;
    }
    if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html');
    else if (!existsSync(file) && existsSync(file + '.html')) file += '.html';
    if (!existsSync(file)) {
      missing.add(path);
      res.writeHead(404).end('not found');
      return;
    }
    res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
    res.end(readFileSync(file));
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve({ port: server.address().port, missing, close: () => server.close() }));
  });
}

/// Launch Chrome headless; resolves a CDP connection {send, on, close}.
async function launch(chrome) {
  const profile = mkdtempSync(join(tmpdir(), 'vix-check-site-'));
  const proc = spawn(chrome, ['--headless=new', '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check', '--disable-gpu', `--user-data-dir=${profile}`, 'about:blank'], { stdio: 'ignore' });
  const portFile = join(profile, 'DevToolsActivePort');
  for (let i = 0; i < 200 && !existsSync(portFile); i++) await new Promise((r) => setTimeout(r, 50));
  if (!existsSync(portFile)) throw new Error('Chrome did not start');
  const [port, path] = readFileSync(portFile, 'utf8').trim().split('\n');
  const ws = new WebSocket(`ws://127.0.0.1:${port}${path}`);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let next = 0;
  const pending = new Map();
  const handlers = [];
  ws.onmessage = (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id !== undefined && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    } else if (msg.method) {
      for (const h of handlers) h(msg);
    }
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const id = ++next;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params, sessionId }));
    });
  const close = () => {
    try {
      ws.close();
    } catch {}
    proc.kill();
    try {
      rmSync(profile, { recursive: true, force: true });
    } catch {}
  };
  return { send, on: (h) => handlers.push(h), close };
}

/// Check the site in dir; resolves the list of problems (empty when fine).
export async function checkSite(dir, chrome, { pages = NARROW_PAGES, widths = WIDTHS } = {}) {
  const problems = [];
  const report = (p) => {
    if (!problems.includes(p)) problems.push(p);
  };
  const srv = await serve(dir);
  const origin = `http://127.0.0.1:${srv.port}`;
  const cdp = await launch(chrome);
  try {
    const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
    const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
    const s = (m, p) => cdp.send(m, p, sessionId);
    let current = '';
    let loaded = null;
    cdp.on(async (msg) => {
      if (msg.sessionId !== sessionId) return;
      const p = msg.params;
      if (msg.method === 'Fetch.requestPaused') {
        const url = new URL(p.request.url);
        if (url.origin === origin || url.protocol === 'data:') {
          s('Fetch.continueRequest', { requestId: p.requestId }).catch(() => {});
        } else if (ALLOWED_HOSTS.some((h) => url.hostname === h || url.hostname.endsWith('.' + h))) {
          s('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 204, responseHeaders: [] }).catch(() => {});
        } else {
          report(`${current}: requests ${url.hostname}, not an allowed host`);
          s('Fetch.failRequest', { requestId: p.requestId, errorReason: 'BlockedByClient' }).catch(() => {});
        }
      } else if (msg.method === 'Runtime.exceptionThrown') {
        report(`${current}: uncaught ${p.exceptionDetails.exception?.description ?? p.exceptionDetails.text}`);
      } else if (msg.method === 'Runtime.consoleAPICalled' && p.type === 'error') {
        report(`${current}: console error: ${p.args.map((a) => a.value ?? a.description ?? '').join(' ')}`);
      } else if (msg.method === 'Log.entryAdded' && p.entry.level === 'error' && !/BlockedByClient|ERR_BLOCKED_BY_CLIENT/.test(p.entry.text)) {
        report(`${current}: console error: ${p.entry.text}`);
      } else if (msg.method === 'Page.loadEventFired' && loaded) {
        loaded();
      }
    });
    await s('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
    await s('Runtime.enable');
    await s('Log.enable');
    await s('Page.enable');
    const visit = async (path) => {
      current = path;
      const done = new Promise((r) => (loaded = r));
      await s('Page.navigate', { url: origin + path });
      await Promise.race([done, new Promise((r) => setTimeout(r, 10000))]);
      await new Promise((r) => setTimeout(r, 300));
    };
    const evaluate = async (expression) => (await s('Runtime.evaluate', { expression, returnByValue: true })).result.value;
    // Crawl every page reachable from the home page.
    const seen = new Set();
    const queue = ['/'];
    const checkedLinks = new Set();
    while (queue.length && seen.size < 300) {
      const path = queue.shift();
      if (seen.has(path)) continue;
      seen.add(path);
      await visit(path);
      const anchors = await evaluate(`[...document.querySelectorAll('a[href]')].map(a => ({href: a.href, target: a.target, rel: a.rel}))`);
      for (const a of anchors ?? []) {
        if (a.target === '_blank' && !a.rel.split(/\s+/).includes('noopener')) {
          report(`${path}: target="_blank" link to ${a.href} without rel="noopener"`);
        }
        const url = new URL(a.href);
        if (url.origin !== origin) continue;
        const target = url.pathname;
        if (checkedLinks.has(target)) continue;
        checkedLinks.add(target);
        const res = await fetch(origin + target);
        if (res.status === 404) report(`${path}: links to ${target}, which does not exist`);
        else if (/^text\/html/.test(res.headers.get('content-type') ?? '')) queue.push(target);
      }
    }
    // Sideways scrolling.
    for (const width of widths) {
      await s('Emulation.setDeviceMetricsOverride', { width, height: 800, deviceScaleFactor: 1, mobile: width < 800 });
      for (const path of pages) {
        await visit(path);
        const over = await evaluate('document.documentElement.scrollWidth - document.documentElement.clientWidth');
        if (over > 1) report(`${path}: scrolls sideways at ${width} px (${over} px too wide)`);
      }
    }
    for (const path of srv.missing) report(`${path} was requested but does not exist`);
    checkSite.crawled = seen.size;
  } finally {
    cdp.close();
    srv.close();
  }
  return problems;
}

/// A page with each fault; checkSite must report every one.
async function selfTest(chrome) {
  const dir = mkdtempSync(join(tmpdir(), 'vix-check-site-test-'));
  const page = (body) => `<!doctype html><meta name="viewport" content="width=device-width"><title>t</title>${body}`;
  mkdirSync(join(dir, 'ok'), { recursive: true });
  writeFileSync(join(dir, 'ok', 'index.html'), page('<p>fine</p>'));
  writeFileSync(
    join(dir, 'index.html'),
    page(`<a href="/ok/">ok</a> <a href="/gone/">gone</a> <img src="/missing.png" alt="">
      <a href="https://github.com/vixide" target="_blank">github</a>
      <a href="https://github.com/vixide/vix" target="_blank" rel="noopener noreferrer">fine</a>
      <script src="https://tracker.invalid/t.js"></script>
      <div style="width:2000px">wide</div>
      <script>console.error('broken')</script>`)
  );
  const problems = await checkSite(dir, chrome, { pages: ['/'], widths: [320] });
  rmSync(dir, { recursive: true, force: true });
  const expected = [
    ['a missing link', /links to \/gone\/, which does not exist/],
    ['a missing asset', /\/missing\.png was requested but does not exist/],
    ['a host outside the allowlist', /requests tracker\.invalid/],
    ['target="_blank" without noopener', /target="_blank" link to https:\/\/github\.com\/vixide without/],
    ['sideways scrolling', /scrolls sideways at 320 px/],
    ['a console error', /console error: broken/]
  ];
  let failed = 0;
  for (const [name, pattern] of expected) {
    const hit = problems.some((p) => pattern.test(p));
    console.log(`  ${hit ? 'ok  ' : 'FAIL'} ${name} is reported`);
    if (!hit) failed++;
  }
  if (problems.some((p) => /noopener noreferrer|\/ok\//.test(p))) {
    console.log('  FAIL a sound link or page is reported');
    failed++;
  }
  if (failed) {
    console.log(problems.map((p) => '       ' + p).join('\n'));
    return 1;
  }
  console.log('check-site self-test: all faults reported');
  return 0;
}

async function main() {
  const chrome = findChrome();
  if (!chrome) {
    console.log('check-site: skipped -- no Chrome or Chromium (set CHROME to one)');
    return 0;
  }
  if (process.argv[2] === '--self-test') return selfTest(chrome);
  const root = join(dirname(fileURLToPath(import.meta.url)), '..');
  const dir = process.argv[2] ?? join(root, 'build');
  if (!existsSync(join(dir, 'index.html'))) {
    console.error(`check-site: no ${join(dir, 'index.html')}; run pnpm run build first`);
    return 1;
  }
  const problems = await checkSite(dir, chrome);
  if (problems.length) {
    console.error(`check-site: ${problems.length} problem(s):`);
    for (const p of problems) console.error('  ' + p);
    return 1;
  }
  console.log(`check-site OK: ${checkSite.crawled} pages, no broken link or asset, outside request, unsafe new-tab link, sideways scroll at ${WIDTHS.join('/')} px or console error`);
  return 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().then((code) => process.exit(code), (err) => {
    console.error('check-site:', err.message);
    process.exit(1);
  });
}
