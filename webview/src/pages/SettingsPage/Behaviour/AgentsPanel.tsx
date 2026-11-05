import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeAgentList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

/**
 * The user's agent files, plugin agents and the agents the app ships. The built-in agent offers each
 * enabled one as a named choice when it starts a task; an agent sets the task's instructions and
 * narrows its tools, and can never grant an approval. The on/off choice is global only.
 */
export function AgentsPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeAgentList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setList(await send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}));
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const toggle = async (name: string, enabled: boolean) => {
    setBusy(name);
    setError('');
    try {
      setList(await send<NativeAgentList>(MessageType.SET_NATIVE_AGENT_ENABLED, { name, enabled }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  const agents = list?.agents ?? [];
  return (
    <SettingSection title={t('agents.title')} description={t('agents.description')}>
      {list?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {!isConnected ? null : agents.length === 0
        ? <p className="py-2 text-sm text-text-secondary">{t('agents.empty')}</p>
        : <ul className="m-0 list-none divide-y divide-border-default p-0">
          {agents.map(agent => (
            <li key={agent.name} className="flex flex-wrap items-center justify-between gap-2 py-3">
              <div className="min-w-0 flex-1 basis-48">
                <p dir="ltr" className="m-0 break-all font-mono text-sm text-text-primary">{agent.name}</p>
                {(agent.bundled || agent.readOnly) && (
                  <p className="m-0 text-xs text-text-tertiary">
                    {agent.bundled && <span>{t('agents.bundled')}</span>}
                    {agent.bundled && agent.readOnly && ' · '}
                    {agent.readOnly && <span>{t('agents.readOnly')}</span>}
                  </p>
                )}
                {/* Two lines at most: a list of long descriptions read as a wall. The whole text
                    is on hover and stays in the page for a screen reader. */}
                {agent.problem
                  ? <p className="m-0 break-words text-xs text-state-warning-fg">{t(`agents.problem.${agent.problem}`)}</p>
                  : <p title={agent.description} className="m-0 line-clamp-2 break-words text-xs text-text-secondary">{agent.description}</p>}
                {agent.tools && (
                  <p dir="ltr" className="m-0 break-words font-mono text-xs text-text-tertiary">
                    {agent.tools.join(', ')}
                  </p>
                )}
              </div>
              <ToggleSwitch
                checked={agent.enabled}
                disabled={Boolean(agent.problem) || busy === agent.name}
                ariaLabel={agent.name}
                onChange={enabled => { void toggle(agent.name, enabled); }}
              />
            </li>
          ))}
        </ul>}
    </SettingSection>
  );
}
