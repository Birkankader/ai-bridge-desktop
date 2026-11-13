import { useCallback, useEffect, useRef, useState } from 'react';
import { SparklesIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeMcpPrompt, type NativeMcpPromptResult, type NativeMcpPromptsResult } from '@/shared';
import { Tooltip } from '@/components/Tooltip';
import { insertIntoComposer } from './composerEvents';

/**
 * User-invoked MCP prompts. The catalogue is retained discovery data; the prompt
 * text is fetched from the server only after the user asks to insert it, and the
 * result goes into the composer draft — nothing is sent to the model here.
 */
export function PromptMenu() {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const rootRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState<NativeMcpPromptsResult | null>(null);
  const [selected, setSelected] = useState<NativeMcpPrompt | null>(null);
  const [args, setArgs] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<'list' | 'insert' | null>(null);
  const [error, setError] = useState('');

  const load = useCallback(async () => {
    setBusy('list');
    setError('');
    try {
      setPage(await send<NativeMcpPromptsResult>(MessageType.GET_NATIVE_MCP_PROMPTS, {}));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }, [send]);

  useEffect(() => {
    if (!open) return;
    const onOutside = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setOpen(false);
    };
    document.addEventListener('mousedown', onOutside);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onOutside);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const toggle = () => {
    const next = !open;
    setOpen(next);
    setSelected(null);
    setArgs({});
    setError('');
    if (next) void load();
  };

  const choose = (prompt: NativeMcpPrompt) => {
    setSelected(prompt);
    setError('');
    const values: Record<string, string> = {};
    for (const argument of prompt.arguments ?? []) values[argument.name] = '';
    setArgs(values);
  };

  const insert = async () => {
    if (!selected) return;
    const missing = (selected.arguments ?? []).some(argument => argument.required && !args[argument.name]?.trim());
    if (missing) {
      setError(t('mcpPrompts.requiredMissing'));
      return;
    }
    setBusy('insert');
    setError('');
    try {
      const provided = Object.fromEntries(
        Object.entries(args).filter(([, value]) => value.trim() !== ''),
      );
      const result = await send<NativeMcpPromptResult>(MessageType.GET_NATIVE_MCP_PROMPT, {
        serverId: selected.serverId,
        name: selected.name,
        arguments: provided,
      });
      const text = result.messages.length === 1
        ? result.messages[0].text
        : result.messages.map(message => `${message.role === 'assistant' ? 'Assistant' : 'User'}: ${message.text}`).join('\n\n');
      insertIntoComposer(text);
      setOpen(false);
      setSelected(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('mcpPrompts.failed'));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="relative shrink-0" ref={rootRef}>
      <Tooltip content={t('mcpPrompts.button')} placement="top">
        <button
          type="button"
          className="workbench-composer-control"
          aria-label={t('mcpPrompts.button')}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={toggle}
        >
          <SparklesIcon className="h-4 w-4" />
        </button>
      </Tooltip>
      {open && (
        <div
          role="dialog"
          aria-label={t('mcpPrompts.title')}
          className="absolute bottom-full start-0 z-30 mb-2 max-h-[70vh] w-[380px] max-w-[calc(100vw-2rem)] space-y-2 overflow-auto rounded-lg border border-border-default bg-surface-raised p-3 shadow-xl"
        >
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-medium">{t('mcpPrompts.title')}</h3>
            <button type="button" aria-label={t('mcpPrompts.cancel')} onClick={() => setOpen(false)} className="rounded p-1 text-text-secondary hover:bg-surface-overlay">
              <XMarkIcon className="h-4 w-4" />
            </button>
          </div>
          <p className="text-xs text-text-secondary">{t('mcpPrompts.explainer')}</p>
          {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
          {busy === 'list' && <p role="status" className="text-xs">{t('mcpPrompts.loading')}</p>}
          {page?.errors.map(item => (
            <p role="alert" key={item.serverId} className="break-words text-xs text-state-warning-fg">{item.serverName}: {item.error}</p>
          ))}
          {!selected && page && page.prompts.length === 0 && <p className="text-xs text-text-secondary">{t('mcpPrompts.empty')}</p>}
          {!selected && page?.prompts.map(prompt => (
            <button
              key={`${prompt.serverId}/${prompt.name}`}
              type="button"
              onClick={() => choose(prompt)}
              className="block w-full rounded border border-border-subtle px-2 py-1.5 text-start hover:bg-surface-overlay"
            >
              <span className="block text-sm">{prompt.title || prompt.name}</span>
              <span className="block break-words text-xs text-text-secondary">{prompt.serverName}{prompt.description ? ` · ${prompt.description}` : ''}</span>
            </button>
          ))}
          {selected && (
            <div className="space-y-2">
              <p className="text-sm font-medium">{selected.title || selected.name}</p>
              <p className="break-words text-xs text-text-secondary">{selected.serverName}{selected.description ? ` · ${selected.description}` : ''}</p>
              {(selected.arguments ?? []).map(argument => (
                <label key={argument.name} className="block text-xs">
                  <span className="block">{argument.name}{argument.required ? ` · ${t('mcpPrompts.required')}` : ''}</span>
                  {argument.description && <span className="block text-text-tertiary">{argument.description}</span>}
                  <input
                    className="mt-1 w-full rounded border border-border-control bg-surface-base px-2 py-1 text-sm"
                    value={args[argument.name] ?? ''}
                    onChange={event => setArgs(current => ({ ...current, [argument.name]: event.target.value }))}
                  />
                </label>
              ))}
              <div className="flex justify-end gap-2">
                <button type="button" className="rounded border border-border-default px-2 py-1 text-xs" onClick={() => setSelected(null)}>
                  {t('mcpPrompts.cancel')}
                </button>
                <button
                  type="button"
                  className="rounded bg-accent-primary px-2 py-1 text-xs text-text-inverse disabled:opacity-50"
                  disabled={busy === 'insert'}
                  onClick={() => void insert()}
                >
                  {busy === 'insert' ? t('mcpPrompts.inserting') : t('mcpPrompts.insert')}
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
