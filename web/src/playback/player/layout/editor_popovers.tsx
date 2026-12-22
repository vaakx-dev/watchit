import { useEffect, useRef, useState, type ChangeEvent } from 'react';
import { Copy, Download, Save, Trash2, Upload, X } from 'lucide-react';
import { DEVICES } from './editor_history';
import {
  hidden_controls,
  restore_all_controls,
  set_control_visible,
  set_timeline_visible,
} from './operations';
import { CONTROL_LABELS, PRESET_LABELS, PRESET_META } from './presets';
import { delete_named_layout, save_named_layout, use_device_layout } from './store';
import type { DeviceKind, PlayerLayout, PresetId } from './types';
import { parse_layout_import, serialize_layout_export } from './validate';

function PresetWireframe({ preset }: { preset: PresetId }) {
  return <div className="le-wireframe" data-preset={preset} aria-hidden="true">
    {preset === 'default' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill small" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar" />
        <div className="le-wf-row"><span className="le-wf-pill" /><span className="le-wf-pill wide" /></div>
      </div>
    </>}
    {preset === 'youtube' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill round small" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar red" />
        <div className="le-wf-row"><span className="le-wf-pill round" /><span className="le-wf-pill round wide" /></div>
      </div>
    </>}
    {preset === 'netflix' && <>
      <div className="le-wf-top"><span className="le-wf-dot" /><span className="le-wf-dot" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar red" />
        <div className="le-wf-row"><span className="le-wf-dots" /><span className="le-wf-title center" /><span className="le-wf-dots" /></div>
      </div>
    </>}
    {preset === 'vlc' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill small" /></div>
      <div className="le-wf-dock">
        <div className="le-wf-bar orange" />
        <div className="le-wf-row"><span className="le-wf-dots" /><span className="le-wf-dots" /></div>
      </div>
    </>}
  </div>;
}

function DeviceChips({
  device,
  is_device_dirty,
  on_change_device,
}: {
  device: DeviceKind;
  is_device_dirty: (device: DeviceKind) => boolean;
  on_change_device: (device: DeviceKind) => void;
}) {
  return <div className="le-chip-row">
    {DEVICES.map(entry => (
      <button key={entry.value} type="button" className="le-chip" data-active={device === entry.value || undefined}
        onClick={() => on_change_device(entry.value)}>
        {entry.label}
        {is_device_dirty(entry.value) && <span className="le-override-dot" />}
      </button>
    ))}
  </div>;
}

function PresetsPopover({
  device,
  layout,
  is_device_dirty,
  on_change_device,
  on_apply_preset,
  on_close,
}: {
  device: DeviceKind;
  layout: PlayerLayout;
  is_device_dirty: (device: DeviceKind) => boolean;
  on_change_device: (device: DeviceKind) => void;
  on_apply_preset: (preset: PresetId) => void;
  on_close: () => void;
}) {
  return <div className="le-popover le-presets-popover" role="dialog" aria-label="Layout presets">
    <div className="le-popover-head">
      <strong>Presets</strong>
      <DeviceChips device={device} is_device_dirty={is_device_dirty} on_change_device={on_change_device} />
      <button type="button" className="le-icon-close" aria-label="Close presets" onClick={on_close}><X /></button>
    </div>
    <div className="le-preset-grid">
      {PRESET_META.map(meta => (
        <button
          key={meta.id}
          type="button"
          className="le-preset-card"
          data-active={layout.preset === meta.id || undefined}
          onClick={() => {
            on_apply_preset(meta.id);
            on_close();
          }}
        >
          <PresetWireframe preset={meta.id} />
          <div className="le-preset-info">
            <strong>{meta.label}</strong>
            <span>{meta.summary}</span>
          </div>
        </button>
      ))}
    </div>
  </div>;
}

function HiddenControlsPopover({
  layout,
  apply_edit,
  on_close,
}: {
  layout: PlayerLayout;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  on_close: () => void;
}) {
  const hidden_list = hidden_controls(layout);
  const hidden_count = hidden_list.length + (layout.timeline.visible ? 0 : 1);

  return <div className="le-popover le-hidden-popover" role="dialog" aria-label="Hidden controls">
    <div className="le-popover-head">
      <strong>Hidden controls</strong>
      {hidden_count > 0 && (
        <button type="button" className="le-chip" onClick={() => apply_edit(restore_all_controls)}>Restore all</button>
      )}
      <button type="button" className="le-icon-close" aria-label="Close hidden controls" onClick={on_close}><X /></button>
    </div>
    {hidden_count === 0 ? (
      <p className="le-empty">All controls are visible.</p>
    ) : (
      <div className="le-hidden-list">
        {!layout.timeline.visible && (
          <div className="le-hidden-row">
            <span>Timeline</span>
            <button type="button" className="le-chip" onClick={() => apply_edit(prev => set_timeline_visible(prev, true))}>Restore</button>
          </div>
        )}
        {hidden_list.map(id => (
          <div key={id} className="le-hidden-row">
            <span>{CONTROL_LABELS[id]}</span>
            <button type="button" className="le-chip" onClick={() => apply_edit(prev => set_control_visible(prev, id, true))}>Restore</button>
          </div>
        ))}
      </div>
    )}
  </div>;
}

function SavedLayoutsPopover({
  device,
  layout,
  is_device_dirty,
  on_change_device,
  apply_edit,
  on_close,
}: {
  device: DeviceKind;
  layout: PlayerLayout;
  is_device_dirty: (device: DeviceKind) => boolean;
  on_change_device: (device: DeviceKind) => void;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  on_close: () => void;
}) {
  const device_state = use_device_layout(device);
  const [save_name, set_save_name] = useState('');
  const [confirm_overwrite, set_confirm_overwrite] = useState<string | null>(null);
  const [import_text, set_import_text] = useState('');
  const [io_message, set_io_message] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);
  const file_input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    set_confirm_overwrite(null);
  }, [device]);

  function default_export_name(): string {
    const device_label = DEVICES.find(entry => entry.value === device)?.label ?? device;
    return `${PRESET_LABELS[layout.preset]} (${device_label})`;
  }

  function handle_save_named() {
    const target_name = (save_name.trim() || `${PRESET_LABELS[layout.preset]} custom`).slice(0, 48) || 'Custom layout';
    const existing = device_state.saved.find(item => item.name.toLowerCase() === target_name.toLowerCase());
    if (existing && confirm_overwrite !== target_name.toLowerCase()) {
      set_confirm_overwrite(target_name.toLowerCase());
      set_io_message({ kind: 'error', text: `"${existing.name}" already exists. Click Overwrite to replace it.` });
      return;
    }
    const saved = save_named_layout(device, target_name, layout);
    set_save_name('');
    set_confirm_overwrite(null);
    set_io_message({ kind: 'ok', text: `Saved "${saved.name}".` });
  }

  function handle_export_copy() {
    const json = serialize_layout_export(layout, save_name.trim() || default_export_name());
    set_import_text(json);
    void navigator.clipboard?.writeText(json).then(
      () => set_io_message({ kind: 'ok', text: 'Copied JSON to clipboard.' }),
      () => set_io_message({ kind: 'ok', text: 'Exported JSON ready below.' }),
    );
  }

  function handle_export_download() {
    const json = serialize_layout_export(layout, save_name.trim() || default_export_name());
    const blob = new Blob([json], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `watchit-layout-${device}.json`;
    link.click();
    URL.revokeObjectURL(url);
    set_io_message({ kind: 'ok', text: `Downloaded watchit-layout-${device}.json.` });
  }

  function handle_import_text(text: string) {
    const result = parse_layout_import(text, device);
    if (!result.ok) {
      set_io_message({ kind: 'error', text: result.error });
      return;
    }
    apply_edit(() => ({ ...result.layout, device }));
    set_confirm_overwrite(null);
    if (result.name) {
      set_save_name(result.name);
      set_io_message({ kind: 'ok', text: `Imported "${result.name}". Click Save to keep it.` });
    } else {
      set_io_message({ kind: 'ok', text: 'Imported layout.' });
    }
  }

  function handle_import_file(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    void file.text().then(
      text => {
        set_import_text(text);
        handle_import_text(text);
      },
      () => {
        set_io_message({ kind: 'error', text: 'Could not read the selected file.' });
      },
    );
    event.target.value = '';
  }

  return <div className="le-popover le-saved-popover" role="dialog" aria-label="Saved layouts and import export">
    <div className="le-popover-head">
      <strong>Layouts</strong>
      <DeviceChips device={device} is_device_dirty={is_device_dirty} on_change_device={on_change_device} />
      <button type="button" className="le-icon-close" aria-label="Close saved layouts" onClick={on_close}><X /></button>
    </div>
    <div className="le-save-row">
      <input type="text" className="le-input" placeholder="Layout name…" value={save_name}
        onChange={event => {
          set_save_name(event.target.value);
          set_confirm_overwrite(null);
        }} />
      <button type="button" className="le-btn primary" onClick={handle_save_named}>
        <Save />
        <span>{confirm_overwrite ? 'Overwrite' : 'Save'}</span>
      </button>
    </div>
    {device_state.saved.length > 0 && (
      <div className="le-saved-list">
        {device_state.saved.map(entry => (
          <div key={entry.id} className="le-saved-row">
            <button type="button" className="le-saved-load" onClick={() => {
              apply_edit(() => entry.layout);
              set_io_message({ kind: 'ok', text: `Loaded "${entry.name}".` });
            }}>{entry.name}</button>
            <button type="button" className="le-icon-close" aria-label={`Delete ${entry.name}`} onClick={() => delete_named_layout(device, entry.id)}>
              <Trash2 />
            </button>
          </div>
        ))}
      </div>
    )}
    <div className="le-io-section">
      <div className="le-io-actions">
        <button type="button" className="le-chip" onClick={handle_export_copy}><Copy /> Copy JSON</button>
        <button type="button" className="le-chip" onClick={handle_export_download}><Download /> Export file</button>
        <button type="button" className="le-chip" onClick={() => file_input.current?.click()}><Upload /> Import file</button>
        <input ref={file_input} type="file" accept="application/json,.json" hidden onChange={handle_import_file} />
      </div>
      <textarea className="le-textarea" rows={4} placeholder="Paste layout JSON to import…" value={import_text}
        onChange={event => set_import_text(event.target.value)} />
      <div className="le-io-footer">
        {io_message && <span className="le-io-msg" data-kind={io_message.kind}>{io_message.text}</span>}
        <button type="button" className="le-btn" onClick={() => handle_import_text(import_text)}>Import JSON</button>
      </div>
    </div>
  </div>;
}

export {
  HiddenControlsPopover,
  PresetsPopover,
  SavedLayoutsPopover,
};
