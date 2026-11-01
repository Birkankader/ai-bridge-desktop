import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { HARNESS_IDS, HARNESS_LABELS, isHarnessId, type HarnessId } from '@/shared';
import type { SettingEntry } from './catalog';
import { useSettingsSearch } from './SettingsSearch';

/**
 * One control over one page: which agent's settings are on screen. It opens on the
 * agent new chats use and follows it when that changes, so what you just chose is what
 * you see next. Looking at another agent changes nothing; only the row above it does.
 *
 * A search result and a link can name the agent (`openSettingsAt(route, { agent })`).
 */
export function AgentTabs({ entries, children }: {
  entries: SettingEntry[];
  children: (entries: SettingEntry[], agent: HarnessId) => ReactNode;
}) {
  const { t } = useTranslation('settings');
  const { scopeSettings, settings } = useSettings();
  const { target } = useSettingsSearch();
  const location = useLocation();
  const configured = scopeSettings[SettingKey.HARNESS] ?? settings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const requested: unknown = location.state?.agent;
  const [chosen, setChosen] = useState<HarnessId | null>(isHarnessId(requested) ? requested : null);

  useEffect(() => { if (isHarnessId(requested)) setChosen(requested); }, [requested]);
  const targetAgent = entries.find((entry) => entry.id === target?.id)?.agent;
  useEffect(() => { if (targetAgent) setChosen(targetAgent); }, [target, targetAgent]);
  const seen = useRef(configured);
  useEffect(() => {
    if (seen.current === configured) return;
    seen.current = configured;
    setChosen(null);
  }, [configured]);

  const agent = chosen ?? (isHarnessId(configured) ? configured : DEFAULT_SETTINGS[SettingKey.HARNESS]);
  return (
    <>
      <div className="workbench-settings-scope-group mb-4 flex-wrap" role="group" aria-label={t('agentTabs.label')}>
        {HARNESS_IDS.map((id) => (
          <button key={id} type="button" aria-pressed={id === agent} onClick={() => setChosen(id)} className="transition-colors">
            {HARNESS_LABELS[id]}
          </button>
        ))}
      </div>
      {children(entries.filter((entry) => entry.agent === agent), agent)}
    </>
  );
}
