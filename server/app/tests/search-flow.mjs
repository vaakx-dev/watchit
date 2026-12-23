import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { DatabaseSync } from 'node:sqlite';

function load_playwright() {
  const base = process.env.PLAYWRIGHT_DIR
    ? resolve(process.env.PLAYWRIGHT_DIR, 'package.json')
    : import.meta.url;
  return createRequire(base)('playwright-core');
}

async function listen(server) {
  const lines = createInterface({ input: server.stdout, signal: AbortSignal.timeout(30000) });
  for await (const line of lines) {
    const match = line.match(/watchit server listening.*(127\.0\.0\.1:\d+)/);
    if (match) return `http://${match[1]}`;
    console.log(line);
  }
  throw new Error('Server did not start');
}

async function create_session(origin) {
  const created = await fetch(`${origin}/api/profiles`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name: 'Demo' }),
    signal: AbortSignal.timeout(10000),
  });
  assert.equal(created.status, 201, 'create profile failed');

  const signed_in = await fetch(`${origin}/api/profiles/1/session`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({}),
    signal: AbortSignal.timeout(10000),
  });
  assert.ok(signed_in.status === 200 || signed_in.status === 201, `sign in failed: ${signed_in.status}`);
  const payload = await signed_in.json();
  assert.equal(typeof payload.token, 'string');
  return { token: payload.token, profile: 1 };
}

function seed_catalog(data_dir) {
  const db = new DatabaseSync(join(data_dir, 'watchit.sqlite'));
  try {
    db.exec('PRAGMA busy_timeout = 10000;');
    const now = Date.now();
    const insert = db.prepare(`
      INSERT OR REPLACE INTO titles (id, kind, title, search, year, genres, anime, popularity, detail, updated_at, verified_at)
      VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?)
    `);
    insert.run(
      'tt9900101',
      'movie',
      'Kestrel Horizon',
      'kestrel horizon',
      2021,
      '["Sci-Fi"]',
      100,
      JSON.stringify({ synopsis: 'Desert planet saga', cast: '', trailers: [], director: '', source_url: '' }),
      now,
      now,
    );
    insert.run(
      'tt9900102',
      'movie',
      'Solstice Harbor',
      'solstice harbor',
      2016,
      '["Sci-Fi"]',
      90,
      JSON.stringify({ synopsis: 'First contact linguistics', cast: '', trailers: [], director: '', source_url: '' }),
      now,
      now,
    );
  } finally {
    db.close();
  }
}

async function verify_browser(origin, session) {
  const { chromium } = load_playwright();
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_PATH || undefined,
    headless: true,
    args: ['--no-sandbox', '--disable-dev-shm-usage'],
  });
  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    await context.addInitScript(stored => {
      window.localStorage.setItem('watchit:session', JSON.stringify(stored));
    }, session);
    const page = await context.newPage();

    const invalid_search_requests = [];
    page.on('response', response => {
      if (response.url().includes('/api/search')) {
        invalid_search_requests.push(`${response.status()} ${response.url()}`);
      }
    });

    await page.goto(`${origin}/#/`, { waitUntil: 'domcontentloaded' });
    const search_field = page.locator('.search-field');
    const search_input = page.locator('#search-input');
    await search_field.waitFor({ state: 'visible', timeout: 15000 });
    await search_field.click({ position: { x: 12, y: 12 } });
    await page.keyboard.type('kestrel', { delay: 15 });

    await page.waitForFunction(() => window.location.hash === '#/search?q=kestrel', { timeout: 10000 });
    assert.equal(await search_input.inputValue(), 'kestrel');

    const results = page.locator('.search-results');
    await results.getByText('Kestrel Horizon', { exact: true }).first().waitFor({ state: 'visible', timeout: 10000 });
    assert.equal(await results.getByText('Solstice Harbor', { exact: true }).count(), 0);

    await page.locator('.search-clear').click();
    await page.waitForFunction(() => window.location.hash === '#/search', { timeout: 10000 });
    assert.equal(await search_input.inputValue(), '');

    await page.goto(`${origin}/#/`, { waitUntil: 'domcontentloaded' });
    await search_field.waitFor({ state: 'visible', timeout: 15000 });
    await page.keyboard.press('Control+k');
    const palette_input = page.getByLabel('Command palette search');
    await palette_input.waitFor({ state: 'visible', timeout: 10000 });
    await palette_input.pressSequentially('solstice', { delay: 15 });

    const palette_list = page.locator('.palette-list');
    await palette_list.getByRole('option', { name: /Solstice Harbor/ }).first().waitFor({ state: 'visible', timeout: 10000 });
    assert.deepEqual(invalid_search_requests, []);
    console.log('search-flow: header typing, search results, clear, and command palette verified');
  } finally {
    await browser.close();
  }
}

const [, , executable, bundle] = process.argv;
const directory = await mkdtemp(join(tmpdir(), 'watchit-search-'));
const data_dir = join(directory, 'data');
try {
  const server = spawn(resolve(executable), [], {
    cwd: directory,
    stdio: ['ignore', 'pipe', 'inherit'],
    env: {
      ...process.env,
      WATCHIT_LISTEN: '127.0.0.1:0',
      WATCHIT_WEB_DIR: resolve(bundle),
      WATCHIT_DATA_DIR: data_dir,
      WATCHIT_TORRENT_PORT: 'off',
      RUST_LOG: 'info',
    },
  });
  const closed = once(server, 'close');
  try {
    const origin = await listen(server);
    const session = await create_session(origin);
    seed_catalog(data_dir);
    await verify_browser(origin, session);
  } finally {
    server.kill();
    await closed;
  }
} finally {
  await rm(directory, { recursive: true, force: true, maxRetries: 3 });
}
