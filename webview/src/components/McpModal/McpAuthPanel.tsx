import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { getAdapter } from '@/adapters';
import { McpAuthenticationState } from '@/shared';
import type { McpAuthView } from '@/hooks/useMcpServerAuthentication';
import { useTranslation } from '@/i18n';
import { ActionButton } from './ActionButton';

const COPIED_FOR_MS = 2000;

/** Same box the detail view has always used for a command to run by hand. */
const MONO_BOX = 'text-sm text-text-secondary bg-surface-hover rounded p-2 font-mono break-all select-text';
const ERROR_BOX = 'p-3 rounded-lg border border-state-error-fg/40 bg-state-error-bg text-sm text-state-error-fg';
const SUCCESS_BOX = 'p-3 rounded-lg border border-state-success-border bg-state-success-bg text-sm text-state-success-fg';
const INFO_BOX = 'text-sm text-text-secondary';

interface Props {
  serverName: string;
  auth: McpAuthView;
  /** Resolves to an error text when the backend refused the address, or null when it took it. */
  onSubmit: (callbackUrl: string) => Promise<string | null>;
  onCancel: () => void;
  onRetry: () => void;
  onDismiss: () => void;
}

/** Only http(s) is handed to the browser: the address comes from the CLI's output, not from us. */
function isHttpUrl(value: string): boolean {
  return /^https?:\/\//i.test(value);
}

/**
 * Where a GUI-driven `claude mcp login` stands, and what the user can do about it.
 *
 * Presentational: the hook owns the run. The status line is one live region, so a
 * screen reader hears each change; the controls sit outside it.
 */
export function McpAuthPanel(props: Props) {
  const { serverName, auth, onSubmit, onCancel, onRetry, onDismiss } = props;
  const { t } = useTranslation('common');

  let message: string;
  let boxClass = INFO_BOX;
  let body: ReactNode = null;

  if (auth.kind === 'terminal-required') {
    message = t('mcpModal.auth.terminalRequired');
    body = (
      <>
        <div dir="ltr" className={MONO_BOX}>{auth.command}</div>
        <div className="grid grid-cols-2 gap-2">
          <CopyButton text={auth.command} />
          <ActionButton label={t('mcpModal.auth.dismiss')} onClick={onDismiss} />
        </div>
      </>
    );
  } else if (auth.kind === 'error') {
    message = t('mcpModal.auth.failed', { error: auth.error });
    boxClass = ERROR_BOX;
    body = <ActionButton label={t('mcpModal.auth.retry')} onClick={onRetry} />;
  } else if (auth.kind === 'interrupted') {
    message = t('mcpModal.auth.interrupted');
    boxClass = ERROR_BOX;
    body = <ActionButton label={t('mcpModal.auth.retry')} onClick={onRetry} />;
  } else {
    const { status } = auth;
    switch (status.state) {
      case McpAuthenticationState.STARTING:
        message = t('mcpModal.auth.starting');
        break;
      case McpAuthenticationState.AWAITING_CALLBACK:
        if (!status.url) {
          // The URL is part of this state; without it the CLI has not printed one yet.
          message = t('mcpModal.auth.starting');
          break;
        }
        message = t('mcpModal.auth.openUrl');
        body = <AwaitingCallback url={status.url} cliError={status.error} onSubmit={onSubmit} onCancel={onCancel} />;
        break;
      case McpAuthenticationState.VERIFYING:
        message = t('mcpModal.auth.verifying');
        body = <ActionButton label={t('mcpModal.auth.cancel')} onClick={onCancel} />;
        break;
      case McpAuthenticationState.SUCCEEDED:
        message = t('mcpModal.auth.succeeded', { name: serverName });
        boxClass = SUCCESS_BOX;
        body = <ActionButton label={t('mcpModal.auth.dismiss')} onClick={onDismiss} />;
        break;
      case McpAuthenticationState.FAILED:
        message = status.error
          ? t('mcpModal.auth.failed', { error: status.error })
          : t('mcpModal.auth.failedNoDetail');
        boxClass = ERROR_BOX;
        body = <ActionButton label={t('mcpModal.auth.retry')} onClick={onRetry} />;
        break;
      case McpAuthenticationState.CANCELLED:
        message = t('mcpModal.auth.cancelled');
        body = <ActionButton label={t('mcpModal.auth.retry')} onClick={onRetry} />;
        break;
      case McpAuthenticationState.TIMED_OUT:
        message = t('mcpModal.auth.timedOut');
        boxClass = ERROR_BOX;
        body = <ActionButton label={t('mcpModal.auth.retry')} onClick={onRetry} />;
        break;
    }
  }

  return (
    <div className="space-y-3">
      <div role="status" aria-live="polite" className={boxClass}>{message}</div>
      {body}
    </div>
  );
}

interface AwaitingCallbackProps {
  url: string;
  /** The CLI's reason for refusing the last pasted address, when it did. */
  cliError?: string;
  onSubmit: (callbackUrl: string) => Promise<string | null>;
  onCancel: () => void;
}

/** The CLI printed the authorization URL and waits for the browser to come back. */
function AwaitingCallback(props: AwaitingCallbackProps) {
  const { url, cliError, onSubmit, onCancel } = props;
  const { t } = useTranslation('common');
  const inputId = useId();
  const [value, setValue] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);

  async function handleOpen(): Promise<void> {
    try {
      await getAdapter().openUrl(url);
    } catch {
      // The link is on screen and can be copied; there is nothing more to do here.
    }
  }

  async function handleSubmit(): Promise<void> {
    if (submitting || value.trim() === '') return;
    setSubmitting(true);
    setSubmitError(null);
    const error = await onSubmit(value);
    // A successful submit moves the run on (verifying), which unmounts this form.
    if (!alive.current) return;
    setSubmitting(false);
    if (error) setSubmitError(error);
  }

  return (
    <div className="space-y-3">
      <div dir="ltr" className={MONO_BOX}>{url}</div>
      <div className="grid grid-cols-2 gap-2">
        {isHttpUrl(url) && <ActionButton label={t('mcpModal.auth.openInBrowser')} onClick={() => void handleOpen()} variant="primary" />}
        <CopyButton text={url} />
      </div>

      {cliError && (
        <div role="alert" className={`${ERROR_BOX} space-y-1`}>
          <div>{t('mcpModal.auth.rejected')}</div>
          <div dir="ltr" className="font-mono break-all">{cliError}</div>
        </div>
      )}

      <form
        className="space-y-2"
        onSubmit={(e) => { e.preventDefault(); void handleSubmit(); }}
      >
        <label htmlFor={inputId} className="block text-sm text-text-secondary">{t('mcpModal.auth.pasteLabel')}</label>
        <input
          id={inputId}
          type="text"
          dir="ltr"
          autoComplete="off"
          spellCheck={false}
          className="w-full text-md font-mono bg-surface-hover border border-border-control rounded px-2 py-1.5 text-text-primary focus:outline-none focus:border-accent-primary disabled:opacity-50"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={t('mcpModal.auth.pastePlaceholder')}
          disabled={submitting}
        />
        {submitError && <p role="alert" className="text-sm text-state-error-fg">{submitError}</p>}
        <div className="grid grid-cols-2 gap-2">
          <ActionButton
            label={t('mcpModal.auth.submit')}
            onClick={() => void handleSubmit()}
            disabled={submitting || value.trim() === ''}
            variant="primary"
          />
          <ActionButton label={t('mcpModal.auth.cancel')} onClick={onCancel} />
        </div>
      </form>
    </div>
  );
}

/** Copies `text` and says so for a moment. The clipboard API may be absent (JCEF, insecure origins). */
function CopyButton({ text }: { text: string }) {
  const { t } = useTranslation('common');
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => () => clearTimeout(timer.current), []);

  async function handleCopy(): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), COPIED_FOR_MS);
  }

  return <ActionButton label={copied ? t('mcpModal.auth.copied') : t('mcpModal.auth.copyLink')} onClick={() => void handleCopy()} />;
}
