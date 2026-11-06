import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeToolCatalogue } from '@/shared';
import { field, fieldLabel, quietButton } from '../styles';
import { MAX_TOOLS, TOOL_NAME } from './agentRules';

interface Props {
  /** null: every tool the task has; a list: only these. */
  value: string[] | null;
  onChange: (next: string[] | null) => void;
  /** The core's list of built-in tools; null while it loads or when it could not be read. */
  catalogue: NativeToolCatalogue | null;
  /** The list could not be read: every name is shown as it is. */
  failed?: boolean;
  disabled?: boolean;
  error?: string;
}

/**
 * An agent's tools: every tool a task has, or only the ones ticked. The built-in tools come from the
 * core's own list, grouped, so names cannot drift. A name the list does not hold (an MCP tool, or one
 * the app does not know) is kept as it is and said to be one; another can be added by name.
 */
export function ToolsField({ value, onChange, catalogue, failed = false, disabled = false, error }: Props) {
  const { t } = useTranslation('teams');
  const baseId = useId();
  const [adding, setAdding] = useState('');
  const [addError, setAddError] = useState('');
  // The list ticked before "Every tool" was chosen, so going back to "Only these" brings it back.
  const lastList = useRef<string[]>(value ?? []);
  useEffect(() => {
    if (value) lastList.current = value;
  }, [value]);
  const known = new Set(catalogue?.tools.map(tool => tool.name) ?? []);
  const others = (value ?? []).filter(name => !known.has(name));
  const chosen = new Set(value ?? []);

  const set = (name: string, on: boolean) => {
    const current = value ?? [];
    onChange(on ? (current.includes(name) ? current : [...current, name]) : current.filter(other => other !== name));
  };
  const add = () => {
    const name = adding.trim();
    if (!name) return;
    if (!TOOL_NAME.test(name)) {
      setAddError(t('agents.editor.toolsAddBad'));
      return;
    }
    setAddError('');
    set(name, true);
    setAdding('');
  };

  return (
    <fieldset data-agent-tools className="m-0 space-y-2 border-0 p-0" aria-describedby={error ? `${baseId}-error` : undefined}>
      <legend className={fieldLabel}>{t('agents.editor.tools')}</legend>
      <div className="flex flex-wrap gap-x-4 gap-y-1">
        <label className="flex items-center gap-1.5 text-sm text-text-primary">
          <input type="radio" name={`${baseId}-mode`} checked={value === null} disabled={disabled} onChange={() => onChange(null)} />
          {t('agents.editor.toolsAll')}
        </label>
        <label className="flex items-center gap-1.5 text-sm text-text-primary">
          <input type="radio" name={`${baseId}-mode`} checked={value !== null} disabled={disabled} onChange={() => onChange([...lastList.current])} />
          {t('agents.editor.toolsSome')}
        </label>
      </div>
      {value === null
        ? <p className="m-0 text-xs text-text-secondary">{t('agents.editor.toolsAllHint')}</p>
        : (
          <div className="space-y-3 rounded-[10px] border border-border-subtle p-2.5">
            <p className={`m-0 text-xs ${value.length > MAX_TOOLS ? 'text-state-warning-fg' : 'text-text-secondary'}`}>
              {value.length === 0 ? t('agents.editor.toolsNone') : t('agents.editor.toolsChosen', { count: value.length, max: MAX_TOOLS })}
            </p>
            {!catalogue && (
              <p role="status" className={`m-0 text-xs ${failed ? 'text-state-warning-fg' : 'text-text-secondary'}`}>
                {failed ? t('agents.editor.toolsFailed') : t('agents.editor.toolsLoading')}
              </p>
            )}
            {catalogue?.groups.map(group => {
              const tools = catalogue.tools.filter(tool => tool.group === group);
              if (tools.length === 0) return null;
              return (
                <fieldset key={group} data-tool-group={group} className="m-0 border-0 p-0">
                  <legend className="text-xs font-semibold text-text-primary">{t(`agents.editor.groups.${group}`)}</legend>
                  <ul className="m-0 mt-1 grid list-none grid-cols-1 gap-x-4 gap-y-1 p-0 sm:grid-cols-2">
                    {tools.map(tool => (
                      <li key={tool.name} className="min-w-0">
                        <label title={tool.summary} className="flex min-w-0 items-start gap-1.5 text-sm text-text-primary">
                          <input type="checkbox" className="mt-0.5" checked={chosen.has(tool.name)} disabled={disabled} onChange={(event) => set(tool.name, event.target.checked)} />
                          <span className="min-w-0">
                            <span dir="ltr" className="block truncate font-mono text-[0.8846rem]">{tool.name}</span>
                            <span className="block truncate text-xs text-text-tertiary">{tool.summary}</span>
                          </span>
                        </label>
                      </li>
                    ))}
                  </ul>
                </fieldset>
              );
            })}
            {others.length > 0 && (
              <fieldset data-tool-group="other" className="m-0 border-0 p-0">
                <legend className="text-xs font-semibold text-text-primary">{t('agents.editor.groups.other')}</legend>
                <ul className="m-0 mt-1 list-none space-y-1 p-0">
                  {others.map(name => (
                    <li key={name} className="min-w-0">
                      <label className="flex min-w-0 items-center gap-1.5 text-sm text-text-primary">
                        <input type="checkbox" checked disabled={disabled} onChange={(event) => set(name, event.target.checked)} />
                        <span dir="ltr" className="min-w-0 truncate font-mono text-[0.8846rem]">{name}</span>
                        <span className="shrink-0 text-xs text-text-tertiary">
                          {name.startsWith('mcp__') ? t('agents.editor.toolMcp') : t('agents.editor.toolUnknown')}
                        </span>
                      </label>
                    </li>
                  ))}
                </ul>
              </fieldset>
            )}
            {!disabled && (
              <div className="space-y-1">
                <label htmlFor={`${baseId}-add`} className={fieldLabel}>{t('agents.editor.toolsAdd')}</label>
                <div className="flex flex-wrap items-center gap-2">
                  <input
                    id={`${baseId}-add`}
                    dir="ltr"
                    value={adding}
                    placeholder="mcp__server__tool"
                    onChange={(event) => { setAdding(event.target.value); setAddError(''); }}
                    onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); add(); } }}
                    className={`${field} min-w-0 flex-1 basis-48 font-mono text-[0.8846rem]`}
                  />
                  <button type="button" onClick={add} disabled={!adding.trim()} className={quietButton}>{t('agents.editor.toolsAddButton')}</button>
                </div>
                {addError && <p role="status" className="m-0 text-xs text-state-error-fg">{addError}</p>}
              </div>
            )}
          </div>
        )}
      {error && <p id={`${baseId}-error`} role="status" data-field-error="tools" className="m-0 text-sm text-state-error-fg">{error}</p>}
    </fieldset>
  );
}
