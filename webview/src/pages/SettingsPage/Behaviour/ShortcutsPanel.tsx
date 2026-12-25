import { useEffect, useRef, useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { hasVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import { useVoiceSettings } from '@/pages/VoiceControlPage/useVoiceSettings';
import { Route } from '@/router';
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
import { openSettingsAt } from '@/utils/openSettingsAt';
import { SettingSection } from '../common';
import { Button } from '@/components/Button';

const KBD = 'rounded border border-border-subtle bg-surface-raised px-1.5 py-0.5 font-mono text-caption text-text-secondary';

/** A key that is a setting of another page: what it is now, and the way to where it is changed. */
function KeyOfAnotherPage({ name, value, onChange }: { name: string; value: string; onChange: () => void }) {
  const { t } = useTranslation('settings');
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-2">
      <span className="min-w-0 flex-1 text-text-primary">{name}</span>
      <kbd className={KBD}>{value}</kbd>
      <Button variant="line" size="sm" aria-label={t('shortcuts.rebind', { name, key: value })} onClick={onChange}>
        {t('shortcuts.change')}
      </Button>
    </li>
  );
}

/** Voice control's key as the core has it: it may be changed, or taken away, on its own page. */
function VoiceControlKey() {
  const { t } = useTranslation('voice');
  const { data } = useVoiceSettings();
  // There before the core answers, and when it cannot: a row that comes late would move the ones under it.
  return (
    <KeyOfAnotherPage name={t('title')} value={data ? data.config.shortcut || t('settings.shortcutNone') : '…'}
      onChange={() => void openSettingsAt(Route.SETTINGS_VOICE, { settingId: 'voice-shortcut' })} />
  );
}

/** The app's keys, one row each: click a key and press the new one. Refused keys leave the binding alone. */
export function ShortcutsPanel() {
  const { t } = useTranslation('settings');
  const { settings, updateSettingWithScope } = useSettings();
  const stored = settings[SettingKey.SHORTCUTS] ?? {};
  const [capturing, setCapturing] = useState<ShortcutId | null>(null);
  const [problem, setProblem] = useState('');
  const list = useRef<HTMLUListElement>(null);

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

  const anyChanged = SHORTCUTS.some(({ id, combo }) => (stored[id] ?? combo) !== combo);
  /** A Reset leaves with the difference it takes back, so the focus goes to a key that stays. */
  const focusKeyIn = (part: Element | null) => part?.querySelector<HTMLElement>('[aria-pressed]')?.focus();

  return (
    <SettingSection
      title={t('shortcuts.title')}
      description={t('shortcuts.description')}
      // As high as the button, there or not: the rows must not move under the pointer when it comes.
      titleAction={<div className="flex min-h-[24px]">{anyChanged && (
        <Button variant="line" size="sm" onClick={() => { setCapturing(null); focusKeyIn(list.current); void save({}); }}>
          {t('shortcuts.resetAll')}
        </Button>
      )}</div>}
    >
      {problem && <p role="alert" className="py-2 text-caption text-state-error-fg">{problem}</p>}
      <ul ref={list} className="divide-y divide-border-default">
        {SHORTCUTS.map(({ id, combo: fallback }) => {
          const combo = stored[id] ?? fallback;
          const waiting = capturing === id;
          return (
            <li key={id} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <span className="min-w-0 flex-1 text-text-primary">{t(`shortcuts.actions.${id}`)}</span>
              {/* Before the key, so the keys stay in one column whichever rows have it. */}
              {combo !== fallback && (
                <Button variant="quiet" size="sm"
                  aria-label={t('shortcuts.resetOne', { name: t(`shortcuts.actions.${id}`) })}
                  onClick={event => {
                    setCapturing(null);
                    focusKeyIn(event.currentTarget.parentElement);
                    void bind(id, fallback);
                  }}
                >
                  {t('shortcuts.reset')}
                </Button>
              )}
              <Button variant="line" size="sm"
                aria-pressed={waiting}
                aria-label={t('shortcuts.rebind', { name: t(`shortcuts.actions.${id}`), key: comboLabel(combo) })}
                onClick={() => {
                  setProblem('');
                  setCapturing(waiting ? null : id);
                }}
              >
                {waiting ? t('shortcuts.pressKeys') : comboLabel(combo)}
              </Button>
            </li>
          );
        })}
        <KeyOfAnotherPage name={t('shortcuts.sendMessage')}
          value={comboLabel(settings[SettingKey.USE_CTRL_ENTER_TO_SEND] ? 'Mod+Enter' : 'Enter')}
          onChange={() => void openSettingsAt(Route.SETTINGS_CHAT, { settingId: 'send-key' })} />
        {hasVoiceControl() && <VoiceControlKey />}
      </ul>
      <h3 className="mt-4 mb-1 text-caption font-semibold text-text-secondary">{t('shortcuts.fixedTitle')}</h3>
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
