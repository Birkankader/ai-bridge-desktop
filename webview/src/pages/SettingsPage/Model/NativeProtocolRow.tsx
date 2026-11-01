import { useTranslation } from '@/i18n';
import { Select, type SelectOption } from '@/components/Select';
import { SettingRow, SettingSaveStatus } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';
import type { NativeProviderProtocol } from '@/shared';

const PROTOCOLS: NativeProviderProtocol[] = ['openai_chat_completions', 'anthropic_messages'];

/** The active profile's protocol. A model ID never selects one. */
export function NativeProtocolRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const options: SelectOption[] = PROTOCOLS.map(protocol => ({ value: protocol, label: t(`native.protocols.${protocol}`) }));
  return <SettingRow label={t('native.protocol')} description={t('native.protocolDescription')}>
    <div>
      <Select
        ariaLabel={t('native.protocol')}
        value={data?.protocol ?? 'openai_chat_completions'}
        options={options}
        disabled={save.state === 'saving'}
        onChange={value => { void save.save({ protocol: value as NativeProviderProtocol }); }}
      />
      {data?.protocol === 'anthropic_messages' && <p className="mt-1 text-xs text-text-tertiary">
        {t('native.protocolAnthropicNote')}
      </p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.protocol')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
