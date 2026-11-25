import { useId, useState } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { field, fieldError, fieldHint, fieldLabel } from '../styles';
import { MAX_ALLOWED_TOOL, MAX_ALLOWED_TOOLS, hasControlChars } from './skillRules';
import { Button } from '@/components/Button';

interface Props {
  value: string[];
  onChange: (next: string[]) => void;
  disabled?: boolean;
  error?: string;
}

/**
 * A skill's `allowed-tools`, as Claude Code writes them (`Read`, `Bash(git tag:*)`): a list to add to
 * and take from. The note under it is fixed, because the list is easy to misread: it approves
 * nothing in AI Bridge, and the copy Claude Code gets from the app leaves it out.
 */
export function AllowedToolsField({ value, onChange, disabled = false, error }: Props) {
  const { t } = useTranslation('teams');
  const ids = useId();
  const [adding, setAdding] = useState('');
  const [addError, setAddError] = useState('');

  const add = () => {
    const tool = adding.trim();
    if (!tool) return;
    if (hasControlChars(tool) || [...tool].length > MAX_ALLOWED_TOOL) {
      setAddError(t('skills.editor.allowedToolsBad', { max: MAX_ALLOWED_TOOL }));
      return;
    }
    setAddError('');
    if (!value.includes(tool)) onChange([...value, tool]);
    setAdding('');
  };

  return (
    <fieldset data-skill-allowed-tools className="m-0 space-y-2 border-0 p-0" aria-describedby={`${ids}-note${error ? ` ${ids}-error` : ''}`}>
      <legend className={fieldLabel}>{t('skills.editor.allowedTools')}</legend>
      <p id={`${ids}-note`} className={fieldHint}>{t('skills.editor.allowedToolsNote')}</p>
      {value.length === 0
        ? <p className="m-0 text-xs text-text-tertiary">{t('skills.editor.allowedToolsNone')}</p>
        : (
          <ul className="m-0 flex list-none flex-wrap gap-1.5 p-0">
            {value.map(tool => (
              <li key={tool} className="flex min-w-0 max-w-full items-center gap-1 rounded-md border border-border-subtle bg-surface-raised ps-2 pe-1 py-0.5">
                <span dir="ltr" title={tool} className="min-w-0 truncate font-mono text-caption text-text-primary">{tool}</span>
                {!disabled && (
                  <button
                    type="button"
                    onClick={() => onChange(value.filter(other => other !== tool))}
                    aria-label={t('skills.editor.allowedToolsRemove', { tool })}
                    className="grid h-5 w-5 shrink-0 place-items-center rounded text-text-secondary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                  >
                    <XMarkIcon aria-hidden="true" className="h-3.5 w-3.5" />
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      {value.length > MAX_ALLOWED_TOOLS && (
        <p className="m-0 text-xs text-state-warning-fg">{t('skills.editor.allowedToolsTooMany', { max: MAX_ALLOWED_TOOLS })}</p>
      )}
      {!disabled && (
        <div className="space-y-1">
          <label htmlFor={`${ids}-add`} className={fieldLabel}>{t('skills.editor.allowedToolsAdd')}</label>
          <div className="flex flex-wrap items-center gap-2">
            <input
              id={`${ids}-add`}
              dir="ltr"
              value={adding}
              placeholder="Bash(git tag:*)"
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => { setAdding(event.target.value); setAddError(''); }}
              onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); add(); } }}
              className={`${field} min-w-0 flex-1 basis-48 font-mono text-caption`}
            />
            <Button variant="line" onClick={add} disabled={!adding.trim()}>{t('skills.editor.allowedToolsAddButton')}</Button>
          </div>
          {addError && <p role="status" className="m-0 text-xs text-state-error-fg">{addError}</p>}
        </div>
      )}
      {error && <p id={`${ids}-error`} role="status" data-field-error="allowedTools" className={fieldError}>{error}</p>}
    </fieldset>
  );
}
