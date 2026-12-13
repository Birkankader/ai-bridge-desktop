import { useCallback, useEffect, useState } from 'react';
import { ArrowPathIcon, CpuChipIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { useBridge } from '@/hooks/useBridge';
import { useHarnessStatuses } from '@/hooks/useHarnessStatuses';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { SettingSection } from '../common';
import { isAcpHarness, MessageType, type AcpHarnessId, type HarnessId } from '@/shared';
import { HarnessCard } from './HarnessCard';

/**
 * One agent AI Bridge can run, with whether it is found here, where, and which
 * version — so the user sees what switching would need before switching. A missing
 * ACP harness installs with one click; one that lives where AI Bridge cannot guess
 * (a source checkout run with `pnpm dsh`) is entered as its location.
 */
export function HarnessStatusSection({ harness: id }: { harness: HarnessId }) {
  const { t } = useTranslation('settings');
  const { send, subscribe } = useBridge();
  const { settings } = useSettings();
  // The window's one answer, shared with the agent switch and the default agent row; an install
  // asks again by itself.
  const { statuses, checking: loading, error: loadError, refresh } = useHarnessStatuses();
  const [installing, setInstalling] = useState<Partial<Record<AcpHarnessId, boolean>>>({});
  const [installErrors, setInstallErrors] = useState<Partial<Record<AcpHarnessId, string>>>({});

  useEffect(() => subscribe(MessageType.HARNESS_INSTALL_STATUS, (msg) => {
    const p = (msg.payload ?? {}) as { harness?: unknown; status?: unknown; error?: unknown };
    if (!isAcpHarness(p.harness)) return;
    const harness = p.harness;
    setInstalling((prev) => ({ ...prev, [harness]: false }));
    setInstallErrors((prev) => ({ ...prev, [harness]: p.status === 'failed' ? String(p.error ?? '') : undefined }));
  }), [subscribe]);

  const install = useCallback(async (harness: AcpHarnessId) => {
    setInstalling((prev) => ({ ...prev, [harness]: true }));
    setInstallErrors((prev) => ({ ...prev, [harness]: undefined }));
    // The outcome arrives as a HARNESS_INSTALL_STATUS broadcast.
    await send(MessageType.INSTALL_HARNESS, { harness }).catch((error: unknown) => {
      setInstalling((prev) => ({ ...prev, [harness]: false }));
      setInstallErrors((prev) => ({ ...prev, [harness]: error instanceof Error ? error.message : String(error) }));
    });
  }, [send]);

  const byId = new Map((statuses ?? []).map((s) => [s.harness, s]));
  const refreshButton = (
    <button
      type="button"
      onClick={() => void refresh()}
      disabled={loading}
      className="inline-flex items-center gap-1.5 rounded px-2 py-1 text-xs text-text-secondary hover:text-text-primary hover:bg-surface-hover disabled:opacity-45"
    >
      <ArrowPathIcon className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
      {loading ? t('harnesses.checking') : t('harnesses.refresh')}
    </button>
  );

  return (
    <SettingSection
      title={<span className="flex items-center gap-2"><CpuChipIcon className="w-5 h-5 text-accent-primary" />{t('harnesses.title')}</span>}
      description={t('harnesses.description')}
      titleAction={refreshButton}
    >
      {loadError && !loading && <p role="alert" className="text-sm text-state-error-fg py-2">{t('harnesses.loadError')}</p>}
      <ul className="py-3">
        <HarnessCard
          harness={id}
          status={byId.get(id) ?? null}
          checking={loading && !byId.has(id)}
          inUse={id === settings[SettingKey.HARNESS]}
          installing={isAcpHarness(id) && installing[id] === true}
          installError={isAcpHarness(id) ? installErrors[id] : undefined}
          onInstall={isAcpHarness(id) ? () => void install(id) : undefined}
          onLocationSaved={() => void refresh()}
        />
      </ul>
    </SettingSection>
  );
}

export const ClaudeStatusPanel = () => <HarnessStatusSection harness="claude" />;
export const OpenCodeStatusPanel = () => <HarnessStatusSection harness="opencode" />;
export const DeepSeekStatusPanel = () => <HarnessStatusSection harness="deepseek" />;
export const CodexStatusPanel = () => <HarnessStatusSection harness="codex" />;
