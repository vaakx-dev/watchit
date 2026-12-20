import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { brotliCompressSync, gzipSync } from 'node:zlib';

async function overlay(bundle, web) {
  const old = '<script type="module" src="/assets/previous.js"></script>';
  await mkdir(join(web, 'assets'), { recursive: true });
  await writeFile(join(web, 'assets/previous.js'), 'document.title = "Previous";');
  await writeFile(join(web, 'index.html'), old);
  await writeFile(join(web, 'index.html.br'), brotliCompressSync(old));
  await writeFile(join(web, 'index.html.gz'), gzipSync(old));
  await cp(bundle, web, {
    recursive: true,
    filter: path => !/[/\\]index\.html\.(br|gz)$/.test(path),
  });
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

async function verify(origin, bundle) {
  const index = await readFile(join(bundle, 'index.html'));
  const html = index.toString();
  assert.match(html, /<script\b[^>]*src="\/assets\/[^"<>]+\.js"/);
  const expected = new Map([['/', index], ['/index.html', index], ['/settings/profile', index]]);
  for (const [, path] of html.matchAll(/(?:src|href)="(\/[^"<>]+)"/g)) {
    expected.set(path, await readFile(join(bundle, path)));
  }
  for (const encoding of ['identity', 'br', 'gzip', 'gzip, deflate, br, zstd']) {
    for (const [path, bytes] of expected) {
      const response = await fetch(origin + path, {
        headers: { 'Accept-Encoding': encoding },
        redirect: 'error',
        signal: AbortSignal.timeout(10000),
      });
      const label = `${path} (Accept-Encoding: ${encoding})`;
      assert.equal(response.status, 200, label);
      const body = Buffer.from(await response.arrayBuffer());
      assert(body.equals(bytes), `${label} differs from the built bundle`);
    }
    console.log(`${encoding}: ${expected.size} paths matched the built bundle`);
  }
}

const [, , executable, bundle] = process.argv;
const directory = await mkdtemp(join(tmpdir(), 'watchit-upgrade-'));
const web = join(directory, 'web');
try {
  await overlay(bundle, web);
  const server = spawn(resolve(executable), [], {
    cwd: directory,
    stdio: ['ignore', 'pipe', 'inherit'],
    env: {
      ...process.env,
      WATCHIT_LISTEN: '127.0.0.1:0',
      WATCHIT_WEB_DIR: web,
      WATCHIT_DATA_DIR: join(directory, 'data'),
      WATCHIT_TORRENT_PORT: 'off',
      RUST_LOG: 'info',
    },
  });
  const closed = once(server, 'close');
  try {
    await verify(await listen(server), bundle);
  } finally {
    server.kill();
    await closed;
  }
} finally {
  await rm(directory, { recursive: true, force: true, maxRetries: 3 });
}
