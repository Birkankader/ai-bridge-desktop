import { useCallback, useEffect, useRef, useState } from 'react';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { basename } from '@/pages/ChatPage/ChatInput/basename';
import { SettingSection } from '../common';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';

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
      {/* Fixed widths, so the numbers of the tables under one another stand in the same columns. */}
      <table className="w-full table-fixed text-caption">
        <thead className="text-text-tertiary">
          <tr>
            <th scope="col" className="py-1 pe-3 text-start font-normal">{first}</th>
            <th scope="col" className="w-24 py-1 pe-3 text-end font-normal">{t('usage.prompt')}</th>
            <th scope="col" className="w-24 py-1 pe-3 text-end font-normal">{t('usage.cached')}</th>
            <th scope="col" className="w-20 py-1 pe-3 text-end font-normal">{t('usage.completion')}</th>
            <th scope="col" className="w-28 py-1 text-end font-normal">{t('usage.cacheShare')}</th>
          </tr>
        </thead>
        <tbody className="text-text-primary">
          {rows.map(({ key, name, totals }) => (
            <tr key={key} className="border-t border-border-subtle">
              <td className="truncate py-1 pe-3" title={name}>{name}</td>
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

/** Whose chats the numbers are of. */
type Scope = 'project' | 'all';

/**
 * Tokens the built-in agent's chats used, from their journals: the open project's as soon as the page
 * opens, every project's only when the user chooses them, because that reads every journal on this
 * computer. Tokens only: a provider profile has no price to multiply by.
 */
export function NativeUsagePanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const directory = useWorkingDirOrNull()?.workingDirectory ?? null;
  // The folder of the chats without a project is not one.
  const workingDir = useSettingsOrNull()?.chatWithoutFolder ? null : directory;
  const [scope, setScope] = useState<Scope>('project');
  const [report, setReport] = useState<UsageReport | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  // The last read asked for: one that ends after it was replaced has nothing to show.
  const newest = useRef(0);

  const read = useCallback(async (project: string | null) => {
    const own = ++newest.current;
    setBusy(true);
    setError('');
    try {
      const answer = await send<UsageReport>(MessageType.GET_NATIVE_USAGE, {
        ...(project ? { workingDir: project } : {}),
        // `getTimezoneOffset` has the opposite sign: a day is the user's own day.
        utcOffsetMinutes: -new Date().getTimezoneOffset(),
      });
      if (own === newest.current) setReport(answer);
    } catch (caught) {
      if (own !== newest.current) return;
      setReport(null);
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      if (own === newest.current) setBusy(false);
    }
  }, [send]);

  useEffect(() => {
    // What is on screen, or still being read, is of the project the window has left.
    newest.current += 1;
    setReport(null);
    setError('');
    setBusy(false);
    if (!isConnected || !workingDir) return;
    setScope('project');
    void read(workingDir);
  }, [isConnected, workingDir, read]);

  const choose = (next: Scope) => {
    setScope(next);
    void read(next === 'project' ? workingDir : null);
  };

  const notReported = t('usage.notReported');

  return (
    <SettingSection title={t('usage.title')} description={t('usage.description')}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pb-3 pt-2">
        {workingDir ? (
          // Choosing reads, and all projects can take a while: the arrow keys only move the focus.
          <Tabs
            look="segmented"
            size="sm"
            activation="manual"
            label={t('usage.scope')}
            value={scope}
            onSelect={choose}
            items={[
              {
                id: 'project',
                label: <span className="block max-w-[18rem] truncate">{t('scope.projectNamed', { name: basename(workingDir) })}</span>,
                title: workingDir,
              },
              { id: 'all', label: t('scope.global') },
            ]}
          />
        ) : (
          <Button variant="line" size="sm" disabled={busy || !isConnected} onClick={() => void read(null)}>
            {t('usage.readAll')}
          </Button>
        )}
        {busy && <p role="status" className="m-0 text-caption text-text-secondary">{t('usage.reading')}</p>}
      </div>
      {error && (
        <div className="flex flex-wrap items-center gap-2 pb-2">
          <p role="alert" className="m-0 text-caption text-state-error-fg">{error}</p>
          {workingDir && <Button variant="quiet" size="sm" onClick={() => choose(scope)}>{t('entryError.retry')}</Button>}
        </div>
      )}
      {/* The last numbers hold their place, unseen, until the next ones come: the page must not close up and open again. */}
      {report && (
        <div aria-hidden={busy} className={`flex flex-col gap-3 pb-3 ${busy ? 'invisible' : ''}`}>
          {report.chats.length === 0 && <p role="status" className="py-1 text-caption text-text-secondary">{t('usage.empty')}</p>}
          {report.truncated && <p role="status" className="text-caption text-state-warning-fg">{t('usage.truncated')}</p>}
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
              {report.daysOmitted > 0 && <p className="text-caption text-text-tertiary">{t('usage.omitted', { count: report.daysOmitted })}</p>}
              <UsageTable
                first={t('usage.chat')}
                notReported={notReported}
                rows={report.chats.map(chat => ({
                  key: chat.sessionId,
                  name: `${chat.parentSessionId ? `${t('usage.child')} ` : ''}${chat.title || chat.sessionId}`,
                  totals: chat,
                }))}
              />
              {report.chatsOmitted > 0 && <p className="text-caption text-text-tertiary">{t('usage.omitted', { count: report.chatsOmitted })}</p>}
            </>
          )}
        </div>
      )}
    </SettingSection>
  );
}
