import { Button } from '@/components/Button';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { hasVoiceControl, openVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import { SettingRow } from '../common';
import { useVoicePanel } from './useVoicePanel';

/** Voice control itself: what it is, the way to open it, and what stands in its way. */
export function VoiceOpenRow() {
  const { t } = useTranslation('voice');
  const { data, loadProblem } = useVoicePanel();
  const here = hasVoiceControl();
  const trouble = loadProblem || data?.notice;
  return (
    <SettingRow label={t('title')} description={(
      <>
        {t('settings.about')}
        {!here && <span className="mt-1 block">{t(isRemotePage() ? 'settings:remote.manageOnComputer' : 'settings.windowsOnly')}</span>}
        {trouble && <span role="alert" className="mt-1 block text-state-error-fg">{trouble}</span>}
      </>
    )}>
      {here && <Button variant="primary" onClick={openVoiceControl}>{t('settings.open')}</Button>}
    </SettingRow>
  );
}
