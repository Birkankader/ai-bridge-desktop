import { useState } from 'react';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { SettingSection } from '../common';

const BUTTON = 'rounded border border-border-default bg-surface-raised px-2 py-1 text-[0.8461rem] text-text-primary hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';

interface Totals {
  requests: number;
  promptTokens: number;
  cachedPromptTokens: number;
  completionTokens: number;
  /** How many requests said anything about the cache. Zero is "the provider did not say", not 0%. */
  cacheReported: number;
}

interface ChatUsage extends Totals {
  sessionId: string;
  cwd?: string | null;
  title?: string | null;
  parentSessionId?: string | null;
}

interface DayUsage extends Totals {
  day: string;
}

interface UsageReport {
  totals: Totals;
  chats: ChatUsage[];
  days: DayUsage[];
  truncated: boolean;
  chatsOmitted: number;
  daysOmitted: number;
  scannedFiles: number;
}

const count = (value: number) => value.toLocaleString();

function cacheShare(totals: Totals, notReported: string): string {
  if (!totals.cacheReported) return notReported;
  if (!totals.promptTokens) return '0%';
  return `${Math.round((totals.cachedPromptTokens / totals.promptTokens) * 100)}%`;
}

function UsageTable({ first, rows, notReported }: {
  first: string;
  rows: Array<{ key: string; name: string; totals: Totals }>;
  notReported: string;
}) {
  const { t } = useTranslation('settings');
  return (
    <div className="max-h-72 overflow-auto">
      <table className="w-full text-[0.8461rem]">
        <thead className="text-text-tertiary">
          <tr>
            <th scope="col" className="py-1 pe-3 text-start font-normal">{first}</th>
            <th scope="col" className="py-1 pe-3 text-end font-normal">{t('usage.prompt')}</th>
            <th scope="col" className="py-1 pe-3 text-end font-normal">{t('usage.cached')}</th>
            <th scope="col" className="py-1 pe-3 text-end font-normal">{t('usage.completion')}</th>
            <th scope="col" className="py-1 text-end font-normal">{t('usage.cacheShare')}</th>
          </tr>
        </thead>
        <tbody className="text-text-primary">
          {rows.map(({ key, name, totals }) => (
            <tr key={key} className="border-t border-border-subtle">
              <td className="max-w-64 truncate py-1 pe-3" title={name}>{name}</td>
              <td className="py-1 pe-3 text-end font-mono">{count(totals.promptTokens)}</td>
              <td className="py-1 pe-3 text-end font-mono">{count(totals.cachedPromptTokens)}</td>
              <td className="py-1 pe-3 text-end font-mono">{count(totals.completionTokens)}</td>
              <td className="py-1 text-end font-mono">{cacheShare(totals, notReported)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * Tokens the built-in agent's chats used, from their journals. Read on request and not when the page
 * opens, because the journals can be large. Tokens only: a provider profile has no price to multiply by.
 */
export function NativeUsagePanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const [report, setReport] = useState<UsageReport | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const read = async (project: string | null) => {
    setBusy(true);
    setError('');
    try {
      setReport(await send<UsageReport>(MessageType.GET_NATIVE_USAGE, {
        ...(project ? { workingDir: project } : {}),
        // `getTimezoneOffset` has the opposite sign: a day is the user's own day.
        utcOffsetMinutes: -new Date().getTimezoneOffset(),
      }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  const notReported = t('usage.notReported');

  return (
    <SettingSection title={t('usage.title')} description={t('usage.description')}>
      <div className="flex flex-wrap gap-2 py-2">
        {workingDir && (
          <button type="button" className={BUTTON} disabled={busy || !isConnected} onClick={() => void read(workingDir)}>
            {t('usage.readProject')}
          </button>
        )}
        <button type="button" className={BUTTON} disabled={busy || !isConnected} onClick={() => void read(null)}>
          {t('usage.readAll')}
        </button>
      </div>
      {busy && <p role="status" className="py-1 text-[0.8461rem] text-text-secondary">{t('usage.reading')}</p>}
      {error && <p role="alert" className="py-1 text-[0.8461rem] text-state-error-fg">{error}</p>}
      {report && !busy && (
        <div className="flex flex-col gap-3 pb-3">
          {report.chats.length === 0 && <p role="status" className="py-1 text-[0.8461rem] text-text-secondary">{t('usage.empty')}</p>}
          {report.truncated && <p role="status" className="text-[0.8461rem] text-state-warning-fg">{t('usage.truncated')}</p>}
          {report.chats.length > 0 && (
            <>
              <UsageTable
                first={t('usage.total')}
                notReported={notReported}
                rows={[{ key: 'total', name: t('usage.requests', { count: report.totals.requests }), totals: report.totals }]}
              />
              <UsageTable
                first={t('usage.day')}
                notReported={notReported}
                rows={report.days.map(day => ({ key: day.day, name: day.day, totals: day }))}
              />
              {report.daysOmitted > 0 && <p className="text-[0.8461rem] text-text-tertiary">{t('usage.omitted', { count: report.daysOmitted })}</p>}
              <UsageTable
                first={t('usage.chat')}
                notReported={notReported}
                rows={report.chats.map(chat => ({
                  key: chat.sessionId,
                  name: `${chat.parentSessionId ? `${t('usage.child')} ` : ''}${chat.title || chat.sessionId}`,
                  totals: chat,
                }))}
              />
              {report.chatsOmitted > 0 && <p className="text-[0.8461rem] text-text-tertiary">{t('usage.omitted', { count: report.chatsOmitted })}</p>}
            </>
          )}
        </div>
      )}
    </SettingSection>
  );
}
