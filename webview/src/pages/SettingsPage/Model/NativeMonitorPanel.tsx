import { useEffect, useState, type ReactNode } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { MessageType } from '@/shared';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { SettingSection } from '../common';

/** How often the page asks while it is on screen. */
const POLL_MS = 3000;

interface MonitorChat {
  sessionId: string;
  title?: string | null;
  cwd?: string | null;
  parentSessionId?: string | null;
  running: boolean;
  mode?: string | null;
  turns: number;
  lastTurnStatus?: unknown;
  retries: number;
  recoveries: number;
  waiting: boolean;
  wait?: { retryAt?: number; attempt?: number; kind?: string; message?: string | null } | null;
  goal?: { status: string; turnsUsed: number; outageAttempts?: number } | null;
  promptTokens: number;
  cachedPromptTokens: number;
  /** How many requests said anything about the cache. Zero is "the provider did not say", not 0%. */
  cacheReported: number;
  journal: { bytes: number; modifiedAt?: string | null; scanning: boolean; unreadable: boolean };
}

interface MonitorError {
  sessionId: string;
  title?: string | null;
  message: string;
  at?: string | null;
}

interface MonitorServer {
  id: string;
  name: string;
  enabled: boolean;
  status?: string;
  tools?: number | null;
  error?: string | null;
}

interface MonitorProcess {
  sessionId: string;
  processId: string;
  command: string;
  running: boolean;
  exitCode?: number | null;
  bytes: number;
}

interface MonitorView {
  at: string;
  running: number;
  chats: MonitorChat[];
  chatCount: number;
  scanning: boolean;
  errors: MonitorError[];
  queue: { limit: number; active: number; queued: number };
  mcp: { servers: MonitorServer[]; error?: string };
  processes: MonitorProcess[];
}

function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function cacheShare(chat: Pick<MonitorChat, 'promptTokens' | 'cachedPromptTokens' | 'cacheReported'>, notReported: string): string {
  if (!chat.cacheReported) return notReported;
  if (!chat.promptTokens) return '0%';
  return `${Math.round((chat.cachedPromptTokens / chat.promptTokens) * 100)}%`;
}

function Heading({ children }: { children: ReactNode }) {
  return <h4 className="pt-2 text-caption font-medium text-text-secondary">{children}</h4>;
}

function Empty({ children }: { children: ReactNode }) {
  return <p className="py-1 text-caption text-text-tertiary">{children}</p>;
}

function ChatState({ chat }: { chat: MonitorChat }) {
  const { t } = useTranslation(['settings', 'chat']);
  const notes: string[] = [chat.running ? t('monitor.running') : t('monitor.idle')];
  if (chat.waiting && chat.wait?.retryAt) {
    notes.push(t('monitor.waitingUntil', { time: new Date(chat.wait.retryAt).toLocaleTimeString() }));
  }
  // How the last turn ended, in the turn inspector's words, unless it ended as asked.
  const ended = chat.lastTurnStatus;
  if (typeof ended === 'string' && ended !== 'completed' && !chat.running) {
    notes.push(t(`chat:turnInspector.status.${ended}`, { defaultValue: ended }));
  }
  if (chat.goal) {
    notes.push(t('monitor.goal', {
      status: t(`chat:goal.status.${chat.goal.status}`, { defaultValue: chat.goal.status }),
      turns: chat.goal.turnsUsed,
    }));
  }
  return <>{notes.join(' · ')}</>;
}

/**
 * The built-in agent as it is now: its chats, the queue, MCP servers, background processes and the
 * latest errors. Read-only, and from what the app already holds; it asks only while it is on screen.
 */
export function NativeMonitorPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [view, setView] = useState<MonitorView | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!isConnected) return;
    let current = true;
    let busy = false;
    const read = async () => {
      if (busy || document.visibilityState === 'hidden') return;
      busy = true;
      try {
        const answer = await send<MonitorView>(MessageType.GET_NATIVE_MONITOR, {});
        if (current) {
          setView(answer);
          setError('');
        }
      } catch (caught) {
        if (current) setError(caught instanceof Error ? caught.message : String(caught));
      } finally {
        busy = false;
      }
    };
    void read();
    const timer = window.setInterval(() => void read(), POLL_MS);
    return () => {
      current = false;
      window.clearInterval(timer);
    };
  }, [send, isConnected]);

  const notReported = t('usage.notReported');

  return (
    <SettingSection title={t('monitor.title')} description={t('monitor.description')}>
      {error && <p role="alert" className="py-1 text-caption text-state-error-fg">{error}</p>}
      {view && (
        <div className="flex flex-col gap-1 pb-3 text-caption text-text-primary">
          <div className="flex flex-wrap items-center gap-x-3">
            <p role="status">
              {t('monitor.summary', {
                active: view.queue.active,
                limit: view.queue.limit,
                queued: view.queue.queued,
              })}
              {view.scanning ? ` · ${t('monitor.scanning')}` : ''}
            </p>
            <button type="button" className="text-text-link underline underline-offset-2"
              onClick={() => void openSettingsAt(Route.SETTINGS_CHAT, { settingId: 'concurrent-chats' })}>
              {t('aibridge:runtime.changeLimit')}
            </button>
          </div>

          <Heading>{t('monitor.chats')}</Heading>
          {view.chats.length === 0 ? (
            <Empty>{t('monitor.noChats')}</Empty>
          ) : (
            <div className="max-h-72 overflow-auto">
              <table className="w-full">
                <thead className="text-text-tertiary">
                  <tr>
                    <th scope="col" className="py-1 pe-3 text-start font-normal">{t('usage.chat')}</th>
                    <th scope="col" className="py-1 pe-3 text-start font-normal">{t('monitor.state')}</th>
                    <th scope="col" className="py-1 pe-3 text-end font-normal">{t('monitor.turns')}</th>
                    <th scope="col" className="py-1 pe-3 text-end font-normal">{t('monitor.retries')}</th>
                    <th scope="col" className="py-1 pe-3 text-end font-normal">{t('usage.cacheShare')}</th>
                    <th scope="col" className="py-1 text-end font-normal">{t('monitor.journal')}</th>
                  </tr>
                </thead>
                <tbody>
                  {view.chats.map((chat) => (
                    <tr key={chat.sessionId} className="border-t border-border-subtle">
                      <td className="max-w-56 truncate py-1 pe-3" title={chat.cwd ?? undefined}>
                        {chat.parentSessionId ? `${t('usage.child')} ` : ''}{chat.title || chat.sessionId}
                      </td>
                      <td className="py-1 pe-3 text-text-secondary">
                        <ChatState chat={chat} />
                      </td>
                      <td className="py-1 pe-3 text-end font-mono">{chat.turns}</td>
                      <td className="py-1 pe-3 text-end font-mono">{chat.retries + chat.recoveries}</td>
                      <td className="py-1 pe-3 text-end font-mono">{cacheShare(chat, notReported)}</td>
                      <td className="py-1 text-end font-mono" title={chat.journal.modifiedAt ?? undefined}>
                        {chat.journal.unreadable ? t('monitor.unreadable') : size(chat.journal.bytes)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {view.chatCount > view.chats.length && (
            <Empty>{t('monitor.olderChats', { count: view.chatCount - view.chats.length })}</Empty>
          )}

          <Heading>{t('monitor.errors')}</Heading>
          {view.errors.length === 0 ? (
            <Empty>{t('monitor.noErrors')}</Empty>
          ) : (
            <ul className="flex flex-col gap-1">
              {view.errors.map((item) => (
                <li key={`${item.sessionId}-${item.at ?? ''}`} className="break-words">
                  <span className="text-text-tertiary">{item.at ? `${new Date(item.at).toLocaleString()} · ` : ''}{item.title || item.sessionId}: </span>
                  <span className="text-state-error-fg">{item.message}</span>
                </li>
              ))}
            </ul>
          )}

          <Heading>{t('monitor.mcp')}</Heading>
          {view.mcp.error && <p role="alert" className="text-state-error-fg">{view.mcp.error}</p>}
          {view.mcp.servers.length === 0 ? (
            !view.mcp.error && <Empty>{t('monitor.noMcp')}</Empty>
          ) : (
            <ul className="flex flex-col gap-1">
              {view.mcp.servers.map((server) => (
                <li key={server.id} className="break-words">
                  {server.name}
                  <span className="text-text-secondary"> · {server.status ?? ''}</span>
                  {typeof server.tools === 'number' && <span className="text-text-secondary"> · {t('monitor.tools', { count: server.tools })}</span>}
                  {server.error && <span className="text-state-error-fg"> · {server.error}</span>}
                </li>
              ))}
            </ul>
          )}

          <Heading>{t('monitor.processes')}</Heading>
          {view.processes.length === 0 ? (
            <Empty>{t('monitor.noProcesses')}</Empty>
          ) : (
            <ul className="flex flex-col gap-1">
              {view.processes.map((process) => (
                <li key={process.processId} className="break-all">
                  <span className="font-mono">{process.command}</span>
                  <span className="text-text-secondary">
                    {' · '}
                    {process.running ? t('monitor.running') : t('monitor.exited', { code: process.exitCode ?? '?' })}
                    {' · '}
                    {size(process.bytes)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </SettingSection>
  );
}
