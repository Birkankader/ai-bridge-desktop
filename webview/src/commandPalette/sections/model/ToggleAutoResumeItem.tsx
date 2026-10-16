import { useEffect } from 'react';
import { StaticItem } from '../../types';
import { i18n } from '@/i18n';
import { enKeyword } from '../../enKeyword';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useSessionContext } from '@/contexts/SessionContext';
import { useAutoResumeOverride } from '@/contexts/AutoResumeOverrideContext';
import { ToggleSwitch } from '@/components/ToggleSwitch';

export const AUTO_RESUME_TOGGLE_EVENT = 'auto-resume-toggle';

/**
 * Model-section toggle for auto-resume, placed right below "Toggle fast mode".
 * Unlike fast mode (a global native Claude setting), this flips the SESSION-LOCAL
 * override: the app setting `autoResumeOnLimit` is the default that seeds every
 * session, and this toggle changes just the current session on top of it —
 * mirroring how Cursor's extension handles thinking/fast mode (global default +
 * per-session override). Before the first message it changes this tab's draft.
 */
export const createToggleAutoResumeItem = (): StaticItem =>
  new StaticItem('toggle-auto-resume', i18n.t('commandPalette:model.toggleAutoResume'), {
    keywords: [enKeyword('commandPalette:model.toggleAutoResume'), 'auto resume', 'auto-resume', 'limit'],
    disabled: false,
    keepOpen: true,
    valueComponent: () => <AutoResumeToggle />,
    action: async () => {
      window.dispatchEvent(new CustomEvent(AUTO_RESUME_TOGGLE_EVENT));
    },
  });

const AutoResumeToggle = () => {
  const { settings } = useSettings();
  const { currentSessionId } = useSessionContext();
  const { getOverride, setOverride } = useAutoResumeOverride();

  // Effective = session override ?? global default. The toggle writes the
  // session override, never the global setting.
  const globalDefault = settings[SettingKey.AUTO_RESUME_ON_LIMIT] ?? DEFAULT_SETTINGS[SettingKey.AUTO_RESUME_ON_LIMIT];
  const enabled = getOverride(currentSessionId) ?? globalDefault;

  const apply = (value: boolean): void => {
    setOverride(currentSessionId, value);
  };

  // Row (Enter/click) toggles the session override.
  useEffect(() => {
    const handler = () => void apply(!enabled);
    window.addEventListener(AUTO_RESUME_TOGGLE_EVENT, handler);
    return () => window.removeEventListener(AUTO_RESUME_TOGGLE_EVENT, handler);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, currentSessionId, setOverride]);

  return (
    <ToggleSwitch
      checked={enabled}
      onChange={(value) => void apply(value)}
      ariaLabel={i18n.t('commandPalette:model.toggleAutoResume')}
      size="small"
    />
  );
};
