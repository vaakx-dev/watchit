import { readdir, readFile, stat, writeFile } from 'node:fs/promises';
import { extname, isAbsolute, join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { brotliCompress, constants, gzip } from 'node:zlib';
import type { Plugin, ResolvedConfig } from 'vite';

const brotli_async = promisify(brotliCompress);
const gzip_async = promisify(gzip);

const MIN_COMPRESS_BYTES = 1024;
const COMPRESSIBLE_EXTENSIONS = new Set([
  '.js',
  '.css',
  '.html',
  '.svg',
  '.json',
  '.webmanifest',
]);

async function collect_files(dir: string): Promise<string[]> {
  const entries = await readdir(dir, { withFileTypes: true });
  const nested = await Promise.all(
    entries.map((entry) => {
      const full_path = join(dir, entry.name);
      return entry.isDirectory() ? collect_files(full_path) : Promise.resolve([full_path]);
    }),
  );
  return nested.flat();
}

function is_compressible(file_path: string): boolean {
  return COMPRESSIBLE_EXTENSIONS.has(extname(file_path).toLowerCase());
}

async function compress_file(file_path: string): Promise<void> {
  if (!is_compressible(file_path)) return;
  const info = await stat(file_path);
  if (info.size <= MIN_COMPRESS_BYTES) return;
  const source = await readFile(file_path);
  const [br, gz] = await Promise.all([
    brotli_async(source, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: 9,
        [constants.BROTLI_PARAM_SIZE_HINT]: source.length,
      },
    }),
    gzip_async(source, { level: 9 }),
  ]);
  const writes: Promise<void>[] = [];
  if (br.length < source.length) {
    writes.push(writeFile(`${file_path}.br`, br));
  }
  if (gz.length < source.length) {
    writes.push(writeFile(`${file_path}.gz`, gz));
  }
  await Promise.all(writes);
}

export function precompress_disabled(env: NodeJS.ProcessEnv = process.env): boolean {
  const raw = env.WATCHIT_PRECOMPRESS?.trim().toLowerCase();
  return raw === '0' || raw === 'false' || raw === 'off';
}

export async function precompress_dir(dir: string): Promise<void> {
  const files = await collect_files(dir);
  await Promise.all(files.map(compress_file));
}

export function precompress_assets(): Plugin {
  let out_dir = '';
  return {
    name: 'watchit-precompress',
    apply: 'build',
    configResolved(config: ResolvedConfig) {
      out_dir = isAbsolute(config.build.outDir)
        ? config.build.outDir
        : resolve(config.root, config.build.outDir);
    },
    async closeBundle() {
      if (!out_dir || precompress_disabled()) return;
      await precompress_dir(out_dir);
    },
  };
}
