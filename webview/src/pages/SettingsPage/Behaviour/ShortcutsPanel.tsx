import { useEffect, useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import {
  FIXED_SHORTCUTS,
  SHORTCUTS,
  comboFromEvent,
  comboLabel,
  defaultCombo,
  setShortcutCapturing,
  validateRebind,
  type RebindResult,
  type ShortcutId,
} from '@/shortcuts/registry';
import { SettingKey } from '@/types/settings';
import { SettingSection } from '../common';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
const BUTTON = `rounded border border-border-default bg-surface-raised px-2 py-1 text-[0.8461rem] text-text-primary hover:bg-surface-hover disabled:opacity-50 ${FOCUS}`;
const KBD = 'rounded border border-border-subtle bg-surface-raised px-1.5 py-0.5 font-mono text-[0.8461rem] text-text-secondary';

/** The app's keys, one row each: click a key and press the new one. Refused keys leave the binding alone. */
export function ShortcutsPanel() {
  const { t } = useTranslation('settings');
  const { settings, updateSettingWithScope } = useSettings();
  const stored = settings[SettingKey.SHORTCUTS] ?? {};
  const [capturing, setCapturing] = useState<ShortcutId | null>(null);
  const [problem, setProblem] = useState('');

  const refusal = (result: Exclude<RebindResult, { ok: true }>): string => {
    switch (result.reason) {
      case 'in-use':
        return t('shortcuts.refusedInUse', { name: t(`shortcuts.actions.${result.other}`) });
      case 'fixed':
        return t('shortcuts.refusedInUse', { name: t(`shortcuts.fixed.${result.other}`) });
      case 'reserved':
        return t('shortcuts.refusedReserved');
      case 'needs-modifier':
        return t('shortcuts.refusedNeedsModifier');
    }
  };

  const save = async (next: Record<string, string>) => {
    try {
      await updateSettingWithScope(SettingKey.SHORTCUTS, next, 'global', { throwOnError: true });
      setProblem('');
    } catch (caught) {
      setProblem(caught instanceof Error ? caught.message : String(caught));
    }
  };

  /** Only what differs from the default is stored, so a later default reaches whoever kept it. */
  const bind = async (id: ShortcutId, combo: string) => {
    const result = validateRebind(id, combo, stored);
    if (!result.ok) {
      setProblem(refusal(result));
      return false;
    }
    const next = { ...stored };
    if (combo === defaultCombo(id)) delete next[id];
    else next[id] = combo;
    await save(next);
    return true;
  };

  // While waiting for keys nothing else may answer them: the registry stops the app's own
  // handlers, and this listener the rest of the page (a key can still be a menu's or a field's).
  useEffect(() => {
    if (!capturing) return;
    setShortcutCapturing(true);
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.key === 'Escape' && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
        setCapturing(null);
        setProblem('');
        return;
      }
      const combo = comboFromEvent(event);
      if (!combo) return;
      void bind(capturing, combo).then(bound => {
        if (bound) setCapturing(null);
      });
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      setShortcutCapturing(false);
    };
    // `bind` closes over the stored bindings, which only change through this panel's own save.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [capturing, stored]);

  const hasOverrides = Object.keys(stored).length > 0;

  return (
    <SettingSection
      title={t('shortcuts.title')}
      description={t('shortcuts.description')}
      titleAction={
        <button type="button" className={BUTTON} disabled={!hasOverrides} onClick={() => { setCapturing(null); void save({}); }}>
          {t('shortcuts.resetAll')}
        </button>
      }
    >
      {problem && <p role="alert" className="py-2 text-[0.8461rem] text-state-error-fg">{problem}</p>}
      <ul className="divide-y divide-border-default">
        {SHORTCUTS.map(({ id, combo: fallback }) => {
          const combo = stored[id] ?? fallback;
          const waiting = capturing === id;
          return (
            <li key={id} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <span className="min-w-0 flex-1 text-text-primary">{t(`shortcuts.actions.${id}`)}</span>
              <button
                type="button"
                className={`${BUTTON} font-mono`}
                aria-pressed={waiting}
                aria-label={t('shortcuts.rebind', { name: t(`shortcuts.actions.${id}`), key: comboLabel(combo) })}
                onClick={() => {
                  setProblem('');
                  setCapturing(waiting ? null : id);
                }}
              >
                {waiting ? t('shortcuts.pressKeys') : comboLabel(combo)}
              </button>
              <button
                type="button"
                className={BUTTON}
                disabled={combo === fallback}
                aria-label={t('shortcuts.resetOne', { name: t(`shortcuts.actions.${id}`) })}
                onClick={() => {
                  setCapturing(null);
                  void bind(id, fallback);
                }}
              >
                {t('shortcuts.reset')}
              </button>
            </li>
          );
        })}
      </ul>
      <h3 className="mt-4 mb-1 text-[0.8461rem] font-semibold text-text-secondary">{t('shortcuts.fixedTitle')}</h3>
      <ul className="divide-y divide-border-default">
        {FIXED_SHORTCUTS.map(({ id, combos }) => (
          <li key={id} className="flex flex-wrap items-center justify-between gap-2 py-2">
            <span className="min-w-0 flex-1 text-text-secondary">{t(`shortcuts.fixed.${id}`)}</span>
            <span className="flex flex-wrap gap-1">
              {combos.map(combo => <kbd key={combo} className={KBD}>{comboLabel(combo)}</kbd>)}
            </span>
          </li>
        ))}
      </ul>
    </SettingSection>
  );
}
