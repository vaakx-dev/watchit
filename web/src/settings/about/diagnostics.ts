import { invoke } from '@tauri-apps/api/core';
import { IS_ANDROID_TAURI, IS_DESKTOP, PLATFORM } from '../../platform/platform';

interface DiagnosticOptions {
  version: string;
  git_sha?: string | null;
  include_app: boolean;
  include_platform: boolean;
  include_route: boolean;
  note?: string;
}

const SECRET_PATTERN = /(token|password|secret|authorization|cookie|pin)\s*[:=]\s*[^\s,;]+/gi;
const HOME_PATH_PATTERN = /([A-Z]:\\Users\\|\/Users\/|\/home\/)[^\\/\s]+/gi;

function redact_diagnostics(raw: string): string {
  return raw
    .replace(SECRET_PATTERN, '$1=[redacted]')
    .replace(HOME_PATH_PATTERN, '$1[redacted]');
}

function extra_revision(version: string, sha?: string | null): string {
  if (!sha) return '';
  const embedded = version.match(/-nightly\.\d+\.g?([a-f0-9]+)$/i)?.[1];
  return embedded && (embedded.startsWith(sha) || sha.startsWith(embedded)) ? '' : sha;
}

function build_diagnostics(options: DiagnosticOptions): string {
  const lines: string[] = [];
  if (options.note?.trim()) {
    lines.push('Note:', options.note.trim(), '');
  }
  if (options.include_app) {
    const revision = extra_revision(options.version, options.git_sha);
    const build = revision ? `${options.version} (${revision})` : options.version;
    lines.push(`App: Watchit ${build}`);
  }
  if (options.include_platform) {
    const viewport = typeof window !== 'undefined' ? `${window.innerWidth}x${window.innerHeight}` : 'unknown';
    const agent = typeof navigator !== 'undefined' ? navigator.userAgent : 'unknown';
    lines.push(`Platform: ${PLATFORM}`, `Viewport: ${viewport}`, `Agent: ${agent}`);
  }
  if (options.include_route && typeof window !== 'undefined') {
    lines.push(`Route: ${window.location.hash || '#/'}`);
  }
  return redact_diagnostics(lines.join('\n'));
}

async function copy_diagnostics_text(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return false;
    }
  }
  return false;
}

async function native_diagnostics_snapshot(): Promise<string | null> {
  if (!IS_DESKTOP && !IS_ANDROID_TAURI) return null;
  try {
    const text = IS_DESKTOP
      ? await invoke<string>('get_diagnostics')
      : await invoke<string>('native_get_diagnostics');
    return text ? redact_diagnostics(text) : null;
  } catch {
    return null;
  }
}

async function copy_diagnostic_report(options: DiagnosticOptions): Promise<boolean> {
  const native = await native_diagnostics_snapshot();
  const base = build_diagnostics(options);
  return copy_diagnostics_text(native ? `${base}\n\n${native}` : base);
}

async function set_shake_to_report(enabled: boolean): Promise<void> {
  if (!IS_ANDROID_TAURI) return;
  try {
    await invoke<void>('native_set_shake_to_report', { enabled });
  } catch {
    return;
  }
}

export {
  build_diagnostics,
  copy_diagnostic_report,
  copy_diagnostics_text,
  extra_revision,
  native_diagnostics_snapshot,
  redact_diagnostics,
  set_shake_to_report,
  type DiagnosticOptions,
};
