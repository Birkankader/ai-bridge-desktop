import { useEffect, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeFormatterFile } from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSection } from '../common';

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function splitExtensions(text: string): string[] {
  return text.split(/[,\s]+/).filter(Boolean);
}

/**
 * The optional formatter after an edit. Global only: the core reads it from the app's own folder and
 * never from a project. The switch stays off until there is something to run.
 */
export function FormatterPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: [MessageType.GET_NATIVE_FORMATTER],
    enabled: isConnected,
    queryFn: () => send<NativeFormatterFile>(MessageType.GET_NATIVE_FORMATTER),
  });
  const data = query.data;
  const [extensions, setExtensions] = useState('');
  const [command, setCommand] = useState('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!data) return;
    setExtensions(data.extensions.join(', '));
    setCommand(data.command);
  }, [data]);

  const save = async (next: Partial<Omit<NativeFormatterFile, 'notice'>>) => {
    setSaving(true);
    setError('');
    try {
      const saved = await send<NativeFormatterFile>(MessageType.UPDATE_NATIVE_FORMATTER, {
        enabled: data?.enabled ?? false,
        extensions: splitExtensions(extensions),
        command,
        ...next,
      });
      client.setQueryData([MessageType.GET_NATIVE_FORMATTER], saved);
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setSaving(false);
    }
  };
  const ready = splitExtensions(extensions).length > 0 && command.trim().length > 0;
  // A formatter that is on cannot be emptied: the core refuses it, and the field shows why.
  const saveField = (changed: boolean) => {
    if (changed) void save({});
  };

  return (
    <SettingSection title={t('formatter.title')} description={t('formatter.description')}>
      {data?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{data.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      <SettingRow label={t('formatter.extensions')} description={t('formatter.extensionsDescription')}>
        <input
          aria-label={t('formatter.extensions')}
          value={extensions}
          disabled={saving || !data}
          placeholder=".rs, .ts"
          className="rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
          onChange={(event) => setExtensions(event.target.value)}
          onBlur={() => saveField(extensions !== (data?.extensions.join(', ') ?? ''))}
        />
      </SettingRow>
      <SettingRow stacked label={t('formatter.command')} description={t('formatter.commandDescription')}>
        <input
          aria-label={t('formatter.command')}
          value={command}
          disabled={saving || !data}
          placeholder="rustfmt $FILE"
          className="w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 font-mono text-sm"
          onChange={(event) => setCommand(event.target.value)}
          onBlur={() => saveField(command !== (data?.command ?? ''))}
        />
      </SettingRow>
      <SettingRow label={t('formatter.enabled')} description={t('formatter.enabledDescription')}>
        <ToggleSwitch
          checked={data?.enabled === true}
          ariaLabel={t('formatter.enabled')}
          disabled={saving || (!ready && data?.enabled !== true)}
          onChange={(checked) => { void save({ enabled: checked }); }}
        />
      </SettingRow>
    </SettingSection>
  );
}
