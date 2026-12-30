import { useCallback } from 'react';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useClaudeSettingsOrNull } from '@/contexts/ClaudeSettingsContext';
import { SettingKey } from '@/types/settings';

/**
 * Settings that exist in the global scope only, the backend's `LAUNCH_KEYS` and `APP_WIDE_KEYS`
 * (`settings/defaults.rs`):
 *
 * - The ones whose value names a program for AI Bridge to run. A project's own
 *   settings file belongs to the repository, and a cloned repository must not
 *   be able to make an "Open file" or "Open terminal" click start any
 *   executable it likes (docs/desktop/ARCHITECTURE.md, porting rule 6).
 * - `checkForUpdatesOnStart`, which is decided once at the start, before any
 *   project is open, and is about the app and not a chat.
 * - `updateChannel`: a cloned repository must not move the app onto another release track.
 * - `autoInstallUpdates`: a cloned repository must not make the app restart, or keep it on an old version.
 * - `nativeSetupClosed`: about this computer; a project cannot bring the first-run setup back or hide it.
 * - `keepAwake`, `keepScreenAwake`: whether this computer may sleep, and its screen turn off and
 *   lock, is the app's choice, not a project's.
 * - `ledgerView`: which interface the person works in; a cloned repository must not switch it.
 * - `autoTextLanguage`: the inbox belongs to no project, and learned notes are kept outside its folder.
 *
 * The backend ignores them in a project file; the settings UI offers them in
 * the global scope only.
 */
export const GLOBAL_ONLY_SETTING_KEYS: readonly string[] = [
  SettingKey.CLI_PATH,
  SettingKey.TERMINAL_APP,
  SettingKey.OPEN_FILES_WITH,
  SettingKey.OPEN_FILES_WITH_CUSTOM,
  SettingKey.HARNESS_PATHS,
  SettingKey.CHECK_FOR_UPDATES_ON_START,
  SettingKey.UPDATE_CHANNEL,
  SettingKey.AUTO_INSTALL_UPDATES,
  SettingKey.SHORTCUTS,
  SettingKey.NATIVE_SETUP_CLOSED,
  SettingKey.KEEP_AWAKE,
  SettingKey.KEEP_SCREEN_AWAKE,
  SettingKey.LEDGER_VIEW,
  SettingKey.AUTO_TEXT_LANGUAGE,
];

/** Whether [key] can only be set globally (see {@link GLOBAL_ONLY_SETTING_KEYS}). */
export function isGlobalOnlySetting(key: string | undefined): boolean {
  return key !== undefined && GLOBAL_ONLY_SETTING_KEYS.includes(key);
}

/**
 * Whether a save leaves the effective value untouched because a project setting
 * already claims that key.
 *
 * Settings resolve global → project, so a global save only changes what the user
 * sees when the project has not taken the key over. Optimistically showing it
 * anyway is what made a global change look applied until the next reload, which
 * reads as "the setting is not being saved" (issue #344).
 *
 * `overrides` is the key list that rides along with every merged settings read —
 * both the app's own settings and Claude's — so this needs no state of its own.
 */
export function isShadowedByProject(
  key: string,
  targetScope: 'global' | 'project',
  overrides: string[] | undefined,
): boolean {
  return targetScope === 'global' && (overrides ?? []).includes(key);
}

/**
 * A predicate for "the open project overrides this key, as seen from the global
 * scope" — what a settings row uses to say the value on screen is not the one in
 * effect, and to stop accepting edits that would change nothing.
 *
 * One hook returning a function rather than one hook per key: a section renders
 * up to five rows, and the keys are known only per row.
 *
 * Absent context reads as "nothing is overridden". This drives a hint on top of
 * a row, so it must never be the reason a settings screen fails to render.
 */
export function useIsOverriddenByProject(): (key: string | undefined) => boolean {
  const settings = useSettingsOrNull();
  const claudeSettings = useClaudeSettingsOrNull();
  const scope = settings?.scope;
  const overrides = settings?.overrides;
  const claudeOverrides = claudeSettings?.overrides;

  return useCallback(
    (key: string | undefined) => {
      if (!key) return false;
      // A project cannot set these at all, so nothing it holds can shadow them.
      if (isGlobalOnlySetting(key)) return false;
      // On the project tab the value on screen is already the winning one, so
      // there is nothing to flag — this is about editing the scope that loses.
      if (scope !== 'global') return false;
      return (overrides ?? []).includes(key) || (claudeOverrides ?? []).includes(key);
    },
    [scope, overrides, claudeOverrides],
  );
}
