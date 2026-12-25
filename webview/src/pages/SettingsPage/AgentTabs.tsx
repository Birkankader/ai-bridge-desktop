import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { HARNESS_IDS, HARNESS_LABELS, isHarnessId, type HarnessId } from '@/shared';
import { useOfferedAgents } from '@/hooks/useHarnessStatuses';
import type { SettingEntry } from './catalog';
import { useSettingsSearch } from './SettingsSearch';
import { Tabs } from '@/components/Tabs';
import { Button } from '@/components/Button';

/**
 * One control over one page: which agent's settings are on screen. It opens on the
 * agent new chats use and follows it when that changes, so what you just chose is what
 * you see next. Looking at another agent changes nothing; only the row above it does.
 *
 * A search result and a link can name the agent (`openSettingsAt(route, { agent })`).
 *
 * The switch lists the built-in agent, the optional agents found on this computer, the default
 * one and the one on screen. **Set up another agent** after it lists the rest, each with a way to
 * its settings (and so to installing it).
 */
export function AgentTabs({ entries, children }: {
  entries: SettingEntry[];
  children: (entries: SettingEntry[], agent: HarnessId) => ReactNode;
}) {
  const { t } = useTranslation('settings');
  const { scope, scopeSettings, settings } = useSettings();
  const { target } = useSettingsSearch();
  const location = useLocation();
  const own = scopeSettings[SettingKey.HARNESS];
  const merged = settings[SettingKey.HARNESS];
  const configured = own ?? merged ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const requested: unknown = location.state?.agent;
  const [chosen, setChosen] = useState<HarnessId | null>(isHarnessId(requested) ? requested : null);

  useEffect(() => { if (isHarnessId(requested)) setChosen(requested); }, [requested, location.key]);
  const targetAgent = entries.find((entry) => entry.id === target?.id)?.agent;
  useEffect(() => { if (targetAgent) setChosen(targetAgent); }, [target, targetAgent]);
  // Another default agent picked in the row above brings its settings up. A scope's own value that
  // only arrives late, or comes with the other scope, is no such pick and leaves the choice alone.
  const seen = useRef({ scope, own, merged });
  useEffect(() => {
    const before = seen.current;
    seen.current = { scope, own, merged };
    if (before.scope === scope && (before.merged !== merged || (before.own !== undefined && before.own !== own))) setChosen(null);
  }, [scope, own, merged]);

  const agent = chosen ?? (isHarnessId(configured) ? configured : DEFAULT_SETTINGS[SettingKey.HARNESS]);
  const { offered, statuses, checking, error, refresh } = useOfferedAgents([
    scopeSettings[SettingKey.HARNESS], settings[SettingKey.HARNESS], agent,
  ]);
  const others = HARNESS_IDS.filter((id) => !offered.includes(id));
  const [othersOpen, setOthersOpen] = useState(false);
  const othersId = useId();

  // Showing an agent's setup from the box puts the focus on its new tab, since its row goes.
  const tabs = useRef<HTMLDivElement>(null);
  const focusTab = useRef(false);
  useEffect(() => {
    if (!focusTab.current) return;
    focusTab.current = false;
    tabs.current?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
  }, [agent]);

  const stateOf = (id: HarnessId) => {
    if (checking) return t('agentTabs.checking');
    return statuses?.some((status) => status.harness === id && !status.installed) ? t('harnesses.notFound') : null;
  };

  return (
    <>
      <div ref={tabs} className="mb-4 flex flex-wrap items-center gap-2">
        {/* The switch carries the same name for a screen reader. */}
        <span aria-hidden className="me-1 text-sm text-text-secondary">{t('agentTabs.label')}</span>
        <Tabs
          look="segmented"
          label={t('agentTabs.label')}
          className="flex-wrap"
          value={agent}
          onSelect={setChosen}
          items={offered.map((id) => ({ id, label: HARNESS_LABELS[id] }))}
        />
        {others.length > 0 && (
          <Button variant="line" size="sm" aria-expanded={othersOpen} aria-controls={othersId}
            onClick={() => setOthersOpen((open) => !open)}>
            {t('agentTabs.others')}
          </Button>
        )}
      </div>
      {othersOpen && others.length > 0 && (
        <div id={othersId} className="mb-4 rounded-[10px] border border-border-subtle bg-surface-raised px-4 py-3">
          <p className="text-caption text-text-tertiary">{t('agentTabs.othersHint')}</p>
          {error && !checking && (
            <p role="alert" className="mt-2 flex flex-wrap items-center gap-2 text-caption text-state-error-fg">
              {t('harnesses.loadError')}
              <Button variant="quiet" size="sm" onClick={() => void refresh()}>{t('harnesses.refresh')}</Button>
            </p>
          )}
          <ul className="mt-1">
            {others.map((id) => {
              const state = error && !checking ? null : stateOf(id);
              return (
                <li key={id} data-other-agent={id} className="flex items-center gap-3 py-1.5">
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm text-text-primary">{HARNESS_LABELS[id]}</span>
                    {state && <span className="block text-caption text-text-tertiary">{state}</span>}
                  </span>
                  <Button size="sm" aria-label={`${t('agentTabs.showSetup')}: ${HARNESS_LABELS[id]}`}
                    onClick={() => { focusTab.current = true; setChosen(id); }}>
                    {t('agentTabs.showSetup')}
                  </Button>
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {children(entries.filter((entry) => entry.agent === agent), agent)}
    </>
  );
}
