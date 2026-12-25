import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { ANTHROPIC_ENDPOINT, OPENAI_ENDPOINT } from './providerPresets';

export const NativeEndpointRow = perProfile(function NativeEndpointRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  useEffect(() => { setDraft(data?.endpoint ?? ''); }, [data?.endpoint]);
  const anthropic = data?.protocol === 'anthropic_messages';
  // A protocol changed before its URL is kept, and cannot be used until the URL names the API.
  const needsMessages = anthropic && Boolean(data?.endpoint) && !data?.endpoint.endsWith('/messages');
  return <SettingRow stacked label={t('native.endpoint')}
    description={t(anthropic ? 'native.endpointDescriptionAnthropic' : 'native.endpointDescription')}>
    <div className="w-full"><input type="url" aria-label={t('native.endpoint')} value={draft}
      placeholder={anthropic ? ANTHROPIC_ENDPOINT : OPENAI_ENDPOINT}
      className="w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
      onChange={event => setDraft(event.target.value)} onBlur={() => {
        if (!data || draft === data.endpoint) return;
        void save.save({ endpoint: draft });
      }} />
      {needsMessages && <p role="status" className="mt-1 text-xs text-state-warning-fg">{t('native.endpointNeedsMessages')}</p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.endpoint')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
