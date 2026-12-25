import { useTranslation } from '@/i18n';
import { SettingSaveStatus } from '../common/SettingSaveStatus';
import { useSavedSetting } from '../common/useSavedSetting';

export function ResponseLanguageInput({ value, inherited, onSave }: {
  value: string;
  /** The language in effect while the field is empty; none means the app's own default. */
  inherited?: string | null;
  onSave: (value: string) => Promise<void>;
}) {
  const { t } = useTranslation('settings');
  const label = t('general.language.label');
  const setting = useSavedSetting(value, onSave, label, 400);
  return <div aria-busy={setting.state === 'saving'}>
    <input type="text" value={setting.value}
      onChange={event => setting.change(event.target.value)}
      onBlur={setting.flush}
      onKeyDown={event => {
        if (event.key === 'Enter' && !event.nativeEvent.isComposing && event.keyCode !== 229) {
          event.preventDefault();
          setting.flush();
        }
      }}
      placeholder={inherited || t('general.language.placeholder')} aria-label={label}
      aria-invalid={setting.state === 'error' || undefined}
      className="w-48 bg-surface-overlay border border-border-control rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary" />
    <SettingSaveStatus state={setting.state} label={label} onRetry={setting.flush} />
  </div>;
}
