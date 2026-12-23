import { useCallback, useEffect, useState } from 'react';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import { microphoneNames, openMicrophone } from '@/pages/VoiceControlPage/microphones';
import { SettingRow } from '../common';

/** Which microphone listens. Windows gives the names only once the app may use a microphone. */
export function MicrophoneChoice({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation('voice');
  const [names, setNames] = useState<string[]>([]);
  const list = useCallback(() => { void microphoneNames().then(setNames, () => setNames([])); }, []);
  useEffect(() => {
    list();
    const devices = navigator.mediaDevices;
    devices?.addEventListener?.('devicechange', list);
    return () => devices?.removeEventListener?.('devicechange', list);
  }, [list]);
  const known = names.filter(Boolean);
  const ask = () => {
    void openMicrophone('').then(stream => {
      stream.getTracks().forEach(track => track.stop());
      list();
    }, () => undefined);
  };
  const offered = [...new Set([...known, value].filter(Boolean))];
  return (
    <SettingRow label={t('settings.microphone')} description={t('settings.microphoneHint')}>
      <div className="flex items-center gap-2">
        {names.length > known.length && <Button variant="quiet" size="sm" onClick={ask}>{t('settings.microphoneAsk')}</Button>}
        <Select ariaLabel={t('settings.microphone')} value={value} onChange={onChange}
          options={[
            { value: '', label: t('settings.microphoneSystem') },
            ...offered.map(name => ({ value: name, label: known.includes(name) ? name : t('settings.microphoneGone', { name }) })),
          ]} />
      </div>
    </SettingRow>
  );
}
