import { is_editable_target, target_element } from '../../platform/desktop_context_menu';
import type { SettingsMenuPage } from './settings_menu';

const IGNORED_STAGE_CONTEXT_SELECTOR = '.window-controls, .settings-menu, .panel-drawer, .shortcuts-backdrop, .sheet, .le-layer, [role="dialog"]';

type StageContextMenuAction = 'allow_default' | 'suppress' | 'open_advanced' | 'close_advanced';

interface StageContextMenuInput {
  default_prevented: boolean;
  target: EventTarget | null;
  pointer_type?: string;
  locked: boolean;
  editing: boolean;
  menu: SettingsMenuPage | null;
}

function resolve_stage_context_menu_action(input: StageContextMenuInput): StageContextMenuAction {
  if (input.default_prevented || is_editable_target(input.target)) return 'allow_default';
  if (input.locked || input.editing || input.pointer_type === 'touch') return 'suppress';
  const element = target_element(input.target);
  if (element?.closest(IGNORED_STAGE_CONTEXT_SELECTOR)) return 'suppress';
  return input.menu === 'advanced' ? 'close_advanced' : 'open_advanced';
}

export {
  IGNORED_STAGE_CONTEXT_SELECTOR,
  resolve_stage_context_menu_action,
  type StageContextMenuAction,
  type StageContextMenuInput,
};
