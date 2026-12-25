import { Button } from '@/components/Button';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import type { SpeechEngine, SpeechModelName } from '@/pages/VoiceControlPage/types';
import { SettingRow } from '../common';

interface Props {
  engine: SpeechEngine;
  /** Speech is read on this computer; while a provider reads it, only what takes up room here, or is about to, is listed. */
  local: boolean;
  /** The model that reads speech now. */
  chosen: SpeechModelName;
  onUse: (model: SpeechModelName) => void;
  onInstall: (model: SpeechModelName) => void;
  onRemove: (model: SpeechModelName) => void;
}

/** The speech models of this computer: download, use and delete them. */
export function SpeechModels({ engine, local, chosen, onUse, onInstall, onRemove }: Props) {
  const { t } = useTranslation('voice');
  const { available, installing, models } = engine;
  if (!available) return local ? <p className="py-3 text-sm text-text-secondary">{t('settings.engineNone')}</p> : null;
  const named = (word: string, name: SpeechModelName) => `${word}: ${t(`settings.model_${name}`)}`;
  return models.filter(({ name, installed }) => local || installed || installing?.model === name).map(({ name, size, installed, kept }) => (
    <SettingRow key={name} label={t(`settings.model_${name}`)}
      description={(
        <>
          {t(`settings.model_${name}Hint`)} {t('settings.megabytes', { size: Math.round(size / 1_000_000) })}
          {installing?.model === name && (
            <progress className="mt-1 block w-full" value={installing.done} max={Math.max(1, installing.total)} aria-label={t('setup.download')} />
          )}
        </>
      )}>
      <div className="flex items-center gap-2">
        {local && installed && (chosen === name
          ? <span className="text-sm text-text-secondary">{t('settings.inUse')}</span>
          : !isRemotePage() && <Button size="sm" aria-label={named(t('settings.use'), name)} onClick={() => onUse(name)}>{t('settings.use')}</Button>)}
        {/* What the app downloads by itself would only come back. */}
        {isRemotePage() || (installed && kept) ? null : installed
          ? <Button variant="quiet" size="sm" aria-label={named(t('settings.remove'), name)} disabled={Boolean(installing)} onClick={() => onRemove(name)}>{t('settings.remove')}</Button>
          : <Button size="sm" aria-label={named(t('setup.download'), name)} disabled={Boolean(installing)} onClick={() => onInstall(name)}>{t('setup.download')}</Button>}
      </div>
    </SettingRow>
  ));
}
