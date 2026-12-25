import type { ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import { unsandboxedWarning, windowsSandbox } from './NativePermissionPreview';

/** Why a card asks in Bypass permissions too (`policy::bypass_card_reason`). */
const ASK_REASONS = ['hook', 'gitMetadata', 'hardlinked', 'memory', 'memoryOutside', 'memoryShared'];

/**
 * The command card's fixed controls: its one-command network switch, the safety warning when the
 * sandbox policy is missing or contradictory, and (as children) the prefix rule editor.
 *
 * They sit outside the scrolling preview. At a 900x600 window the preview can shrink and scroll,
 * but these stay directly above the answers, so a click on "always allow…" cannot open an editor
 * the user never sees.
 */
export function CommandApprovalExtras({ preview, networkAllowed, onNetworkChange, children }: {
  preview: unknown;
  networkAllowed: boolean;
  onNetworkChange?: (allowed: boolean) => void;
  children?: ReactNode;
}) {
  const { t } = useTranslation('chat');
  const proposal = preview && typeof preview === 'object' ? preview as Record<string, unknown> : {};
  // Set only in Bypass permissions, where a card is rare enough to need saying why it is here.
  const askReason = typeof proposal.askReason === 'string' && ASK_REASONS.includes(proposal.askReason)
    ? <p data-ask-reason className="m-0 text-xs text-state-warning-fg">{t(`native.askReason.${proposal.askReason}`)}</p>
    : null;
  // Only a command has a sandbox policy or a network switch; file, MCP and plan cards render
  // nothing else here and keep their previous layout.
  if (typeof proposal.command !== 'string') return askReason;
  const sandbox = windowsSandbox(proposal.sandbox);
  const required = sandbox?.kind === 'required';
  const secretVariables = Array.isArray(proposal.secretVariables)
    ? proposal.secretVariables.filter((name): name is string => typeof name === 'string')
    : [];
  return (
    <div data-command-approval-fixed className="space-y-2">
      {askReason}
      {secretVariables.length > 0 && <p data-secret-variables className="m-0 break-all text-xs text-text-secondary">
        {t('native.secretVariables', { names: secretVariables.join(', ') })}
      </p>}
      {!required && <p data-command-warning className="m-0 text-xs text-state-warning-fg">
        {t(unsandboxedWarning(proposal.sandbox))}
      </p>}
      {required && onNetworkChange && <label className="flex items-start gap-2 rounded border border-border-subtle bg-surface-hover px-2 py-1.5 text-xs text-text-primary">
        <input
          type="checkbox"
          checked={networkAllowed}
          onChange={(event) => onNetworkChange(event.target.checked)}
          className="mt-0.5 accent-accent-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
        />
        <span>
          {t('native.networkAllow')}
          <span className="block text-text-secondary">{t('native.networkNote')}</span>
        </span>
      </label>}
      {children}
    </div>
  );
}
