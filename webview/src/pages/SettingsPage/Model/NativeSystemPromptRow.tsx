import { useEffect, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeSystemPromptFile } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow, StatusChip } from '../common';
import { letGoOfField } from '../common/letGoOfField';
import { Button } from '@/components/Button';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The built-in agent's system prompt: global only, saved when focus leaves the box. The row says
 * whether it is the app's own text or a changed one; the text itself opens on request.
 */
export function NativeSystemPromptRow() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const { data } = useQuery({
    queryKey: [MessageType.GET_NATIVE_SYSTEM_PROMPT],
    enabled: isConnected,
    queryFn: () => send<NativeSystemPromptFile>(MessageType.GET_NATIVE_SYSTEM_PROMPT),
  });
  const [open, setOpen] = useState(false);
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

  // The state and its button fit beside the label; the box, a notice and a refusal need the width.
  return <SettingRow stacked={open || Boolean(data?.notice || error)}
    label={t('native.systemPrompt')} description={t('native.systemPromptDescription')}>
    <div className="space-y-2">
      {/* At the row's end, open or not, so the button stays where it was pressed. */}
      <div className="flex items-center justify-end gap-3">
        {data && <StatusChip tone={data.custom ? 'pending' : 'neutral'}>
          {t(data.custom ? 'native.systemPromptChanged' : 'native.systemPromptDefault')}
        </StatusChip>}
        <Button size="sm" disabled={!data} aria-expanded={open}
          aria-label={`${t(open ? 'native.done' : 'native.edit')}: ${t('native.systemPrompt')}`}
          onClick={() => { letGoOfField(); setOpen(now => !now); }}>
          {t(open ? 'native.done' : 'native.edit')}
        </Button>
      </div>
      {data?.notice && <p role="status" className="text-sm text-state-warning-fg">{data.notice}</p>}
      {open && <div className="space-y-1">
        <textarea
          aria-label={t('native.systemPrompt')}
          rows={12}
          spellCheck={false}
          value={draft}
          disabled={!data || saving}
          className="w-full resize-y rounded border border-border-control bg-surface-overlay px-3 py-1.5 font-mono text-xs"
          onChange={event => setDraft(event.target.value)}
          onBlur={commit}
        />
        <Button variant="line" size="sm"
          disabled={!data?.custom || saving}
          onClick={restore}
        >
          {t('native.systemPromptRestore')}
        </Button>
      </div>}
      {/* Outside the box: closing it saves, and a refusal must still be seen. */}
      {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
    </div>
  </SettingRow>;
}
