import { useEffect } from 'react';
import { StaticItem } from '../../types';
import { i18n } from '@/i18n';
import { enKeyword } from '../../enKeyword';
import { useSessionContext } from '@/contexts/SessionContext';
import { AUTO_RESUME_DEFAULT, useAutoResumeOverride } from '@/contexts/AutoResumeOverrideContext';
import { ToggleSwitch } from '@/components/ToggleSwitch';

export const AUTO_RESUME_TOGGLE_EVENT = 'auto-resume-toggle';

/**
 * Model-section toggle for auto-resume, placed right below "Toggle fast mode".
 * Unlike fast mode (a global native Claude setting), this flips the SESSION-LOCAL
 * override: auto-resume is on by default in every session (there is no setting),
 * and this toggle changes just the current session on top of it —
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
  const { currentSessionId } = useSessionContext();
  const { getOverride, setOverride } = useAutoResumeOverride();

  // Effective = session override ?? the default, which is always on. The toggle
  // writes the session override.
  const enabled = getOverride(currentSessionId) ?? AUTO_RESUME_DEFAULT;

  const apply = (value: boolean): void => {
    setOverride(currentSessionId, value);
  };

  // Row (Enter/click) toggles the session override.
  useEffect(() => {
    const handler = () => setOverride(currentSessionId, !enabled);
    window.addEventListener(AUTO_RESUME_TOGGLE_EVENT, handler);
    return () => window.removeEventListener(AUTO_RESUME_TOGGLE_EVENT, handler);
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
