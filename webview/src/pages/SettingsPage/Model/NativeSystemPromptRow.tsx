import { useEffect, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeSystemPromptFile } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The built-in agent's system prompt: global only, saved when focus leaves the box. */
export function NativeSystemPromptRow() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const { data } = useQuery({
    queryKey: [MessageType.GET_NATIVE_SYSTEM_PROMPT],
    enabled: isConnected,
    queryFn: () => send<NativeSystemPromptFile>(MessageType.GET_NATIVE_SYSTEM_PROMPT),
  });
  const [draft, setDraft] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => { if (data) setDraft(data.text); }, [data]);

  const run = async (call: () => Promise<NativeSystemPromptFile>) => {
    setSaving(true);
    setError('');
    try {
      client.setQueryData([MessageType.GET_NATIVE_SYSTEM_PROMPT], await call());
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setSaving(false);
    }
  };
  const commit = () => {
    if (!data || draft === data.text) return;
    void run(() => send<NativeSystemPromptFile>(MessageType.UPDATE_NATIVE_SYSTEM_PROMPT, { text: draft }));
  };
  const restore = () => {
    void run(() => send<NativeSystemPromptFile>(MessageType.DELETE_NATIVE_SYSTEM_PROMPT));
  };

  return <SettingRow stacked label={t('native.systemPrompt')} description={t('native.systemPromptDescription')}>
    <div className="w-full space-y-1">
      {data?.notice && <p role="status" className="text-sm text-state-warning-fg">{data.notice}</p>}
      <textarea
        aria-label={t('native.systemPrompt')}
        rows={12}
        spellCheck={false}
        value={draft}
        disabled={!data || saving}
        className="w-full resize-y rounded border border-border-default bg-surface-overlay px-3 py-1.5 font-mono text-xs"
        onChange={event => setDraft(event.target.value)}
        onBlur={commit}
      />
      {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
      <button
        type="button"
        disabled={!data?.custom || saving}
        onClick={restore}
        className="rounded border border-border-default px-2 py-1 text-xs disabled:opacity-45"
      >
        {t('native.systemPromptRestore')}
      </button>
    </div>
  </SettingRow>;
}
