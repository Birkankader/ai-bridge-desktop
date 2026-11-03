import { useEffect, useRef } from 'react';
import { useTranslation } from '@/i18n';
import { hasHiddenChars } from '@/utils/hiddenChars';

/**
 * A prefix the core can bind: plain words only, no quotes and nothing that could chain, redirect or
 * substitute. The core checks the same thing against the exact command; this is the immediate
 * hint, not the gate.
 */
export function isPlainRulePrefix(text: string): boolean {
  const trimmed = text.trim();
  return trimmed.length > 0
    && trimmed.length <= 512
    && !/[;&|><`%^(){}'"$\r\n]/.test(trimmed)
    // A remembered rule the user cannot read in full is not one they chose.
    && !hasHiddenChars(trimmed)
    && trimmed.split(/\s+/).every(word => word.length > 0);
}

/**
 * The prefix a rule would remember, with the scope choice. Shown in the card's body after the user
 * picks the rule answer, so the prefix can be edited before anything is remembered.
 */
export function RuleEditor({ prefix, scope, error, busy, onPrefix, onScope, onSubmit, onCancel }: {
  prefix: string;
  scope: 'chat' | 'all';
  error: string;
  busy: boolean;
  onPrefix: (value: string) => void;
  onScope: (value: 'chat' | 'all') => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation('chat');
  const inputRef = useRef<HTMLInputElement>(null);
  // Opening the editor is the user's click: the prefix is the only thing to type, so it takes
  // focus immediately instead of leaving the keyboard on the hidden answer list.
  useEffect(() => {
    inputRef.current?.focus();
  }, []);
  return (
    <div data-rule-editor className="mt-2 space-y-2 rounded-lg border border-border-default bg-surface-base p-3">
      <p className="m-0 text-[1.0385rem] font-semibold text-text-primary">{t('native.ruleEditorTitle')}</p>
      <input
        ref={inputRef}
        dir="ltr"
        value={prefix}
        onChange={(event) => onPrefix(event.target.value)}
        disabled={busy}
        aria-label={t('native.rulePrefixLabel')}
        placeholder={t('native.rulePrefixLabel')}
        className="w-full rounded-[9px] border border-border-default bg-transparent px-3 py-2 font-mono text-[1.0385rem] text-text-primary focus:border-border-focus focus:outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
      />
      <div role="radiogroup" aria-label={t('native.ruleScopeLabel')} className="flex flex-wrap gap-3 text-[0.9615rem] text-text-secondary">
        {(['chat', 'all'] as const).map((value) => (
          <label key={value} className="flex items-center gap-1.5">
            <input
              type="radio"
              name="permission-rule-scope"
              checked={scope === value}
              onChange={() => onScope(value)}
              disabled={busy}
              className="accent-accent-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            />
            {t(value === 'chat' ? 'native.ruleScopeChat' : 'native.ruleScopeAll')}
          </label>
        ))}
      </div>
      {error && <p role="alert" className="m-0 text-[0.923rem] text-state-error-fg">{error}</p>}
      <div className="flex gap-2">
        <button
          type="button"
          onClick={onSubmit}
          disabled={busy}
          className="rounded-md bg-accent-primary px-3 py-1.5 text-[0.9615rem] font-medium text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-60 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
        >
          {t('native.ruleConfirm')}
        </button>
        <button
          type="button"
          onClick={onCancel}
          disabled={busy}
          className="rounded-md border border-border-default px-3 py-1.5 text-[0.9615rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
        >
          {t('native.ruleCancel')}
        </button>
      </div>
    </div>
  );
}
