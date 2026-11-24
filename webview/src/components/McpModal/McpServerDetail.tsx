import { useState } from 'react';
import { ChevronLeftIcon, ChevronDownIcon, ChevronUpIcon } from '@heroicons/react/20/solid';
import { McpServer, McpServerStatus, McpTransportType, canAuthenticate } from '@/shared';
import { McpToolsNeedCliSessionError, useMcpServerTools } from '@/hooks/useMcpServerTools';
import { useMcpServerAuthentication } from '@/hooks/useMcpServerAuthentication';
import { useTranslation } from '@/i18n';
import { ActionButton } from './ActionButton';
import { McpAuthPanel } from './McpAuthPanel';
import { McpStatusBadge } from './McpStatusBadge';

/** Scopes a server can live in that the CLI `add`/`remove` commands can manage. */
const EDITABLE_SCOPES = ['user', 'project', 'local'];

interface Props {
  server: McpServer;
  onBack: () => void;
  onEdit: (server: McpServer) => void;
  onReconnect: (name: string) => Promise<void>;
  onClearAuth: (name: string) => Promise<void>;
  onToggleEnabled: (name: string, enabled: boolean) => Promise<void>;
  onRemove: (name: string, scope: string) => Promise<void>;
}

export function McpServerDetail(props: Props) {
  const { t } = useTranslation('common');
  const { server, onBack, onEdit, onReconnect, onClearAuth, onToggleEnabled, onRemove } = props;
  const [toolsOpen, setToolsOpen] = useState(false);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  // Outcome of the last sign-out, shown where a terminal hint used to be.
  const [notice, setNotice] = useState<{ tone: 'info' | 'error'; text: string } | null>(null);
  const { auth, start, submit, cancel, reset } = useMcpServerAuthentication(server.name);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const busy = busyAction !== null;
  const isClaudeAiProxy = server.config?.type === McpTransportType.CLAUDEAI_PROXY;
  const canAuth = canAuthenticate(server);
  // Editable only when we have a transport config we could re-create via the CLI,
  // and the scope is one `claude mcp add/remove` actually manages. claude.ai
  // connectors (claudeai-proxy / null config) are provisioned elsewhere — no Edit.
  const canEdit =
    server.config != null &&
    !isClaudeAiProxy &&
    EDITABLE_SCOPES.includes(server.scope as string);
  const isConnected = server.status === McpServerStatus.CONNECTED;
  const isDisabled = server.status === McpServerStatus.DISABLED;
  const isFailed = server.status === McpServerStatus.FAILED;
  const needsAuth = server.status === McpServerStatus.NEEDS_AUTH;

  // The list already carries the tool list when it came from a running CLI, so
  // asking again would open a second connection to a server whose answer is
  // already on screen. Absent `tools` is the case that still needs asking; an
  // empty array is an answer, not a gap (see McpServer.tools).
  const { data: fetchedTools = [], isFetching: toolsLoading, error: toolsError } = useMcpServerTools(
    server.name,
    server.config,
    isConnected && server.tools === undefined,
  );
  const tools = server.tools ?? fetchedTools;

  async function wrap(action: string, fn: () => Promise<void>): Promise<void> {
    setBusyAction(action);
    setNotice(null);
    try {
      await fn();
    } finally {
      setBusyAction(null);
    }
  }

  async function handleReconnect(): Promise<void> {
    await wrap('reconnect', () => onReconnect(server.name));
  }

  async function handleAuthenticate(): Promise<void> {
    await wrap('authenticate', start);
  }

  async function handleRetryAuthenticate(): Promise<void> {
    reset();
    await handleAuthenticate();
  }

  async function handleClearAuth(): Promise<void> {
    await wrap('clear-auth', async () => {
      try {
        await onClearAuth(server.name);
        // The panel above still holds the previous run's outcome (typically "Signed in
        // to …"), which the sign-out has just made untrue. Forget it: otherwise the
        // success box stays up and its presence keeps the Authenticate CTA hidden.
        reset();
        setNotice({ tone: 'info', text: t('mcpModal.auth.signedOut', { name: server.name }) });
      } catch (err) {
        const error = err instanceof Error ? err.message : String(err);
        setNotice({ tone: 'error', text: t('mcpModal.auth.signOutFailed', { error }) });
      }
    });
  }

  async function handleToggle(): Promise<void> {
    await wrap('toggle', () => onToggleEnabled(server.name, isDisabled));
  }

  async function handleRemove(): Promise<void> {
    await wrap('remove', () => onRemove(server.name, server.scope as string));
    onBack();
  }

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* Header */}
      <div className="flex items-center gap-2 px-2.5 pt-4 pb-2">
        <button
          onClick={onBack}
          className="flex items-center gap-1 text-md text-text-secondary hover:text-text-primary transition-colors"
        >
          <ChevronLeftIcon className="w-6 h-6 rtl:-scale-x-100" />
          <span>{t('mcpModal.detail.backToList')}</span>
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto px-4 py-2 space-y-4">
        {/* Error box — above server name, Cursor style */}
        {server.error && (
          <div className="p-3 rounded-lg border border-state-error-fg/40 bg-state-error-bg text-sm text-state-error-fg">
            {server.error}
          </div>
        )}

        {/* Unresolved ${VAR} placeholders. Warning rather than error: the server
            may well be running, just configured with the literal placeholder text
            instead of a value — the quiet failure #364 was filed for. */}
        {server.missingVars && server.missingVars.length > 0 && (
          <div className="p-3 rounded-lg border border-state-warning-fg/40 bg-state-warning-bg text-sm text-state-warning-fg">
            {t('mcpModal.detail.missingVars', { vars: server.missingVars.join(', ') })}
          </div>
        )}

        {/* Server header */}
        <div className="flex items-center justify-between">
          <h3 className="text-xl font-mono text-base font-semibold text-text-primary leading-none m-0">{server.name}</h3>
          <div className="flex items-center gap-2">
            <McpStatusBadge status={server.status} />
            {/* Edit chip — badge shape, but button background/border (see onEdit) */}
            {canEdit && (
              <button
                type="button"
                onClick={() => onEdit(server)}
                disabled={busy}
                className="inline-flex items-center gap-1 text-sm font-medium px-2.5 py-1.5 rounded-md flex-shrink-0 border border-border-default bg-surface-hover text-text-primary hover:bg-surface-raised transition-colors disabled:opacity-50"
              >
                {t('mcpModal.detail.edit')}
              </button>
            )}
          </div>
        </div>

        {/* Config details */}
        {server.config && (
          <div className="text-sm text-text-tertiary space-y-0.5">
            <div>{t('mcpModal.detail.type', { value: server.config.type })}</div>
            {server.config.command && (
              <div className="font-mono truncate">
                {server.config.command}
                {server.config.args?.length ? ' ' + server.config.args.join(' ') : ''}
              </div>
            )}
            {server.config.url && (
              <div className="font-mono truncate">{server.config.url}</div>
            )}
          </div>
        )}

        {/* Sign-out outcome */}
        {notice && (
          <div
            role="status"
            className={
              notice.tone === 'error'
                ? 'p-3 rounded-lg border border-state-error-fg/40 bg-state-error-bg text-sm text-state-error-fg'
                : 'text-sm text-text-secondary bg-surface-hover rounded p-2'
            }
          >
            {notice.text}
          </div>
        )}

        {/* Sign-in (claude mcp login) progress */}
        {auth && (
          <McpAuthPanel
            serverName={server.name}
            auth={auth}
            onSubmit={submit}
            onCancel={cancel}
            onRetry={() => void handleRetryAuthenticate()}
            onDismiss={reset}
          />
        )}

        {/* Action buttons — order: Authenticate(CTA) → Reconnect → Clear auth → Disable */}
        <div className="flex flex-col gap-4">
          {/* Authenticate — CTA primary, topmost. The panel above owns the flow once it has started. */}
          {canAuth && (needsAuth || isFailed) && auth === null && (
            <ActionButton
              label={t('mcpModal.detail.authenticate')}
              anyBusy={busy}
              activeAction="authenticate"
              busyAction={busyAction}
              onClick={handleAuthenticate}
              variant="primary"
            />
          )}

          {/* Reconnect */}
          {!isDisabled && (
            <ActionButton
              label={t('mcpModal.detail.reconnect')}
              busyLabel={t('mcpModal.detail.reconnecting')}
              anyBusy={busy}
              activeAction="reconnect"
              busyAction={busyAction}
              onClick={handleReconnect}
            />
          )}

          {/* Clear authentication */}
          {canAuth && !isClaudeAiProxy && isConnected && (
            <ActionButton
              label={t('mcpModal.detail.clearAuth')}
              anyBusy={busy}
              activeAction="clear-auth"
              busyAction={busyAction}
              onClick={handleClearAuth}
            />
          )}

          {/* Enable / Disable */}
          <ActionButton
            label={isDisabled ? t('mcpModal.detail.enable') : t('mcpModal.detail.disable')}
            anyBusy={busy}
            activeAction="toggle"
            busyAction={busyAction}
            onClick={handleToggle}
            variant={isDisabled ? 'primary' : 'secondary'}
          />
        </div>

        {/* View tools — from the list when a running CLI reported them, otherwise
            fetched live via MCP tools/list for connected servers */}
        {isConnected && (
          <div>
            {toolsLoading && tools.length === 0 ? (
              <span className="text-sm text-text-tertiary">{t('mcpModal.detail.loadingTools')}</span>
            ) : toolsError instanceof McpToolsNeedCliSessionError ? (
              /* Not a failure: this path has no CLI session, and the CLI is what
                 holds the sign-in. Say where the list comes from instead of
                 reporting an error the user cannot act on. */
              <span className="text-sm text-text-tertiary">
                {t('mcpModal.detail.loadToolsNeedsChat')}
              </span>
            ) : toolsError ? (
              <span className="text-sm text-state-error-fg">{t('mcpModal.detail.loadToolsError')}</span>
            ) : tools.length > 0 ? (
              <>
                <button
                  className="flex items-center gap-1 text-sm text-text-secondary hover:text-text-primary transition-colors"
                  onClick={() => setToolsOpen((p) => !p)}
                >
                  {toolsOpen ? (
                    <ChevronUpIcon className="w-4 h-4" />
                  ) : (
                    <ChevronDownIcon className="w-4 h-4" />
                  )}
                  {t('mcpModal.detail.viewTools', { count: tools.length })}
                </button>
                {toolsOpen && (
                  <ul className="mt-2 space-y-3.5 ps-8">
                    {tools.map((tool) => (
                      <li key={tool.name} className="list-disc">
                        <div className="flex items-center gap-2">
                          <span className="font-mono text-text-tertiary">{tool.name}</span>
                          {tool.annotations?.readOnly && (
                            <span className="px-1 py-0.5 rounded bg-surface-hover text-text-tertiary">{t('mcpModal.detail.readOnly')}</span>
                          )}
                          {tool.annotations?.destructive && (
                            <span className="px-1 py-0.5 rounded bg-state-error-bg text-state-error-fg">{t('mcpModal.detail.destructive')}</span>
                          )}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </>
            ) : null}
          </div>
        )}

        {/* Remove */}
        <div className="pt-2">
          {confirmDelete ? (
            <div className="space-y-2">
              <p className="text-xs text-text-secondary">{t('mcpModal.detail.removeConfirm', { name: server.name })}</p>
              <div className="flex gap-2">
                <button
                  className="flex-1 text-xs py-1.5 rounded bg-state-error-bg text-state-error-fg hover:opacity-80 transition-opacity"
                  onClick={handleRemove}
                  disabled={busy}
                >
                  {t('mcpModal.detail.remove')}
                </button>
                <button
                  className="flex-1 text-xs py-1.5 rounded bg-surface-hover text-text-secondary hover:bg-surface-raised transition-colors"
                  onClick={() => setConfirmDelete(false)}
                >
                  {t('mcpModal.detail.cancel')}
                </button>
              </div>
            </div>
          ) : (
            <button
              className="text-xs text-state-error-fg hover:underline underline-offset-2"
              onClick={() => setConfirmDelete(true)}
            >
              {t('mcpModal.detail.removeServer')}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
