import { Component, type ErrorInfo, type ReactNode } from 'react';
import { Copy, RotateCcw, Trash2 } from 'lucide-react';
import { version as app_version } from '../../package.json';
import { local_storage, session_storage } from '../platform/storage';
import { build_diagnostics, copy_diagnostics_text } from '../settings/about/diagnostics';

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
  copied: boolean;
}

class ErrorBoundary extends Component<Props, State> {
  override state: State = { error: null, copied: false };

  static getDerivedStateFromError(error: Error): State {
    return { error, copied: false };
  }

  override componentDidCatch(_error: Error, _info: ErrorInfo) {
    return;
  }

  private async copy() {
    const message = this.state.error?.stack ?? this.state.error?.message ?? 'Unknown error';
    const text = build_diagnostics({
      version: app_version,
      include_app: true,
      include_platform: true,
      include_route: true,
      note: message,
    });
    const ok = await copy_diagnostics_text(text);
    if (ok) this.setState({ copied: true });
  }

  private reset_cache() {
    try {
      local_storage()?.clear();
      session_storage()?.clear();
    } catch {
      undefined;
    }
    window.location.reload();
  }

  override render() {
    if (!this.state.error) return this.props.children;
    return <div className="crash-screen" role="alert">
      <div className="crash-card">
        <h1>Watchit ran into a problem</h1>
        <p className="crash-message">{this.state.error.message || 'An unexpected error interrupted this screen.'}</p>
        <div className="crash-actions">
          <button type="button" className="button primary" onClick={() => window.location.reload()}>
            <RotateCcw />Reload
          </button>
          <button type="button" className="button secondary" onClick={() => void this.copy()}>
            <Copy />{this.state.copied ? 'Copied' : 'Copy diagnostics'}
          </button>
          <button type="button" className="button secondary" onClick={() => this.reset_cache()}>
            <Trash2 />Reset local cache
          </button>
        </div>
      </div>
    </div>;
  }
}

export { ErrorBoundary };
