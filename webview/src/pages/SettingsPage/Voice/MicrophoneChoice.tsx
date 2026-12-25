import { useCallback, useEffect, useState } from 'react';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { microphoneNames, openMicrophone } from '@/pages/VoiceControlPage/microphones';

/** Which microphone listens. Windows gives the names only once the app may use a microphone. */
export function MicrophoneChoice({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation('voice');
  // Null while they were not read: this device's own microphones say nothing about the computer's.
  const [names, setNames] = useState<string[] | null>(null);
  const [refused, setRefused] = useState(false);
  const list = useCallback(() => {
    if (navigator.mediaDevices && !isRemotePage()) void microphoneNames().then(setNames, () => setNames(null));
  }, []);
  useEffect(() => {
    list();
    const devices = navigator.mediaDevices;
    devices?.addEventListener?.('devicechange', list);
    return () => devices?.removeEventListener?.('devicechange', list);
  }, [list]);
  const known = (names ?? []).filter(Boolean);
  const hidden = names !== null && names.length > known.length;
  const ask = () => {
    setRefused(false);
    void openMicrophone('').then(stream => {
      stream.getTracks().forEach(track => track.stop());
      list();
    }, () => setRefused(true));
  };
  const offered = [...new Set([...known, value].filter(Boolean))];
  return (
    <div className="flex flex-wrap items-center justify-end gap-2">
      {hidden && <Button variant="quiet" size="sm" onClick={ask}>{t('settings.microphoneAsk')}</Button>}
      <Select ariaLabel={t('settings.microphone')} value={value} onChange={onChange}
        options={[
          { value: '', label: t('settings.microphoneSystem') },
          ...offered.map(name => ({ value: name, label: names === null || hidden || known.includes(name) ? name : t('settings.microphoneGone', { name }) })),
        ]} />
      {refused && <span role="alert" className="basis-full text-end text-sm text-state-error-fg">{t('settings.microphoneRefused')}</span>}
    </div>
  );
}
