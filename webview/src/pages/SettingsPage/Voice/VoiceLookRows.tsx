import { useTranslation } from '@/i18n';
import { MARK_COLOURS, MARK_SIZES, VOICE_PLACES, VOICE_SKINS } from '@/pages/VoiceControlPage/types';
import { VoiceChoice } from './VoiceChoice';
import { VoiceSetting } from './VoiceSetting';

/** What the bar and the marks it draws on the screen look like. */

export function VoiceSkinRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.skin')} description={t('settings.skinHint')}>
      {({ config, set }) => <VoiceChoice name="skin" known={VOICE_SKINS} value={config.skin} onChange={skin => set({ skin })} />}
    </VoiceSetting>
  );
}

export function VoicePlaceRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.place')} description={t('settings.placeHint')}>
      {({ config, set }) => <VoiceChoice name="place" known={VOICE_PLACES} value={config.place} onChange={place => set({ place })} />}
    </VoiceSetting>
  );
}

export function VoiceMarkSizeRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.markSize')} description={t('settings.markSizeHint')}>
      {({ config, set }) => <VoiceChoice name="markSize" known={MARK_SIZES} value={config.markSize} onChange={markSize => set({ markSize })} />}
    </VoiceSetting>
  );
}

export function VoiceMarkColourRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.markColour')}>
      {({ config, set }) => <VoiceChoice name="markColour" known={MARK_COLOURS} value={config.markColour} onChange={markColour => set({ markColour })} />}
    </VoiceSetting>
  );
}
