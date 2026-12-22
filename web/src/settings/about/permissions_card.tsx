import { CheckCircle2, RotateCw, Settings } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  get_android_permissions,
  open_android_app_settings,
  request_android_permission,
  subscribe_android_permissions,
  type AndroidPermissionName,
  type AndroidPermissions,
  type PermissionStatus,
} from '../../platform/android_permissions';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';

interface PermissionItem {
  name: AndroidPermissionName;
  label: string;
  hint: string;
}

const ITEMS: readonly PermissionItem[] = [
  {
    name: 'notifications',
    label: 'Notifications',
    hint: 'Show download progress and playback status in the notification shade.',
  },
  {
    name: 'install_updates',
    label: 'Install app updates',
    hint: 'Allow Watchit to install downloaded APK updates directly.',
  },
  {
    name: 'battery_optimization',
    label: 'Background reliability',
    hint: 'Prevent Android from throttling active downloads and streams.',
  },
];

function PermissionControl({
  name,
  status,
  on_enable,
}: {
  name: AndroidPermissionName;
  status: PermissionStatus | undefined;
  on_enable: (permission: AndroidPermissionName) => void;
}) {
  if (!status) {
    return <span className="setting-value">…</span>;
  }
  if (status.granted) {
    return <span className="permission-granted">
      <CheckCircle2 />
      Enabled
    </span>;
  }
  return <button type="button" className="button secondary small" onClick={() => on_enable(name)}>
    Enable
  </button>;
}

function error_text(cause: unknown): string {
  if (typeof cause === 'string' && cause.trim()) return cause.trim();
  if (cause instanceof Error && cause.message.trim()) return cause.message.trim();
  return 'Could not load Android permissions.';
}

function PermissionsCard() {
  const [permissions, set_permissions] = useState<AndroidPermissions | null>(null);
  const [error, set_error] = useState<string | null>(null);
  const active_ref = useRef(true);

  const refresh = useCallback(() => {
    set_error(null);
    return get_android_permissions()
      .then(next => {
        if (!active_ref.current) return;
        set_permissions(next);
        set_error(null);
      })
      .catch(cause => {
        if (active_ref.current) set_error(error_text(cause));
      });
  }, []);

  useEffect(() => {
    active_ref.current = true;
    void refresh();
    const unsubscribe = subscribe_android_permissions(next => {
      if (!active_ref.current) return;
      set_permissions(next);
      set_error(null);
    });
    const on_visible = () => {
      if (document.visibilityState === 'visible') void refresh();
    };
    const on_focus = () => { void refresh(); };
    window.addEventListener('focus', on_focus);
    document.addEventListener('visibilitychange', on_visible);
    return () => {
      active_ref.current = false;
      unsubscribe();
      window.removeEventListener('focus', on_focus);
      document.removeEventListener('visibilitychange', on_visible);
    };
  }, [refresh]);

  const handle_enable = (name: AndroidPermissionName) => {
    void request_android_permission(name).catch(cause => {
      set_error(error_text(cause));
    });
  };

  return <SettingGroup title="Permissions">
    {error && <SettingRow label="Could not check permissions" hint={error}>
      <button type="button" className="button secondary small" onClick={() => void refresh()}>
        <RotateCw />
        Retry
      </button>
    </SettingRow>}
    {!error && ITEMS.map(item => (
      <SettingRow key={item.name} label={item.label} hint={item.hint}>
        <PermissionControl
          name={item.name}
          status={permissions?.[item.name]}
          on_enable={handle_enable}
        />
      </SettingRow>
    ))}
    <SettingRow label="Android app settings" hint="Manage all Watchit permissions in system settings.">
      <button type="button" className="button secondary small" onClick={() => void open_android_app_settings()}>
        <Settings />
        Open settings
      </button>
    </SettingRow>
  </SettingGroup>;
}

export { PermissionsCard };
