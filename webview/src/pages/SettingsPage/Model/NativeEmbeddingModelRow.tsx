import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type CodeIndexList } from '@/shared';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { Button } from '@/components/Button';

/**
 * The model the built-in agent's `search_code` indexes a project with. An empty box clears it,
 * which takes the tool away. Under it: what the indexes made so far hold on this computer, and
 * the one button that removes them (a chat's next search makes its project's again).
 */
export const NativeEmbeddingModelRow = perProfile(function NativeEmbeddingModelRow() {
  const { t, i18n } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const indexes = useQuery({ queryKey: [MessageType.GET_CODE_INDEXES], enabled: isConnected,
    queryFn: () => send<CodeIndexList>(MessageType.GET_CODE_INDEXES) });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const remove = async () => {
    setBusy(true);
    setError('');
    try {
      client.setQueryData([MessageType.GET_CODE_INDEXES], await send<CodeIndexList>(MessageType.DELETE_CODE_INDEXES));
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };
  const count = indexes.data?.indexes.length ?? 0;
  const size = (() => {
    const megabytes = (indexes.data?.bytes ?? 0) / (1024 * 1024);
    try {
      return new Intl.NumberFormat(i18n.language, { style: 'unit', unit: 'megabyte', maximumFractionDigits: 1 }).format(megabytes);
    } catch {
      return `${megabytes.toFixed(1)} MB`;
    }
  })();
  return <SettingRow stacked label={t('native.embeddingModel')} description={t('native.embeddingModelDescription')}>
    <div className="w-full">
      <ModelIdField label={t('native.embeddingModel')} value={data?.embeddingModel ?? ''}
        onSave={model => { void save.save({ embeddingModel: model.trim() === '' ? null : model.trim() }); }} />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.embeddingModel')} onRetry={save.retry} />
      {count > 0 && <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-text-secondary">
        <span>{t('native.codeIndexes', { projects: count, size })}</span>
        <Button variant="line" size="sm" disabled={busy} onClick={() => void remove()}>
          {t('native.deleteCodeIndexes')}
        </Button>
      </div>}
      {error && <p role="alert" className="mt-1 text-xs text-state-error-fg">{error}</p>}
    </div>
  </SettingRow>;
});
