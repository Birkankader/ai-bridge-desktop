import { useEffect, useRef, useState } from 'react';
import { KeyIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { ApprovalPanel } from '../ApprovalPanel';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

/**
 * The built-in agent asks for a secret. The value goes to the core with the answer and to nothing
 * else: it is not logged, not stored in the request and not kept here after it is submitted, so a
 * refused value is typed again rather than held in the page.
 *
 * Cancel only declines this request. The model hears that the user said no and the turn goes on;
 * it is the same as the deny answer of any card, not "stop what you are doing".
 */
export function SecretRequestCard({ permission, onSubmit, onDeny }: {
  permission: PendingPermission;
  onSubmit: (value: string) => void | Promise<boolean>;
  onDeny: () => void | Promise<boolean>;
}) {
  const { t } = useTranslation('chat');
  const [value, setValue] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);
  const busy = permission.status === 'sending';
  const preview = permission.nativePreview && typeof permission.nativePreview === 'object'
    ? permission.nativePreview as Record<string, unknown> : {};
  const name = String(preview.name ?? permission.input.name ?? '');
  const reason = String(preview.reason ?? permission.input.reason ?? '');

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const submit = () => {
    if (busy || !value) return;
    setValue('');
    void onSubmit(value);
  };

  return (
    <ApprovalPanel
      busy={busy}
      error={permission.error}
      title={t('native.secret.title', { name })}
      icon={<KeyIcon />}
      subtitle={reason || undefined}
      beforeOptions={(
        <form
          data-secret-request
          className="space-y-2"
          onSubmit={(event) => { event.preventDefault(); submit(); }}
        >
          <label className="block text-[0.9615rem] text-text-secondary">
            {t('native.secret.label')}
            <input
              ref={inputRef}
              type="password"
              dir="ltr"
              autoComplete="off"
              spellCheck={false}
              value={value}
              disabled={busy}
              onChange={(event) => setValue(event.target.value)}
              className="mt-1 w-full rounded-[9px] border border-border-default bg-transparent px-3 py-2 font-mono text-[1.0385rem] text-text-primary focus:border-border-focus focus:outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            />
          </label>
          <p className="m-0 text-xs text-text-secondary">{t('native.secret.note')}</p>
          <div className="flex gap-2">
            <button
              type="submit"
              disabled={busy || !value}
              className="rounded-md bg-accent-primary px-3 py-1.5 text-[0.9615rem] font-medium text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            >
              {t('native.secret.submit')}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => { void onDeny(); }}
              className="rounded-md border border-border-default px-3 py-1.5 text-[0.9615rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            >
              {t('native.secret.cancel')}
            </button>
          </div>
        </form>
      )}
      hideAnswers
      options={[]}
      onOptionSelect={() => {}}
      onCancel={() => { void onDeny(); }}
    />
  );
}
