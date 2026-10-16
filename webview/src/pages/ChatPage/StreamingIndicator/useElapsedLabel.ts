import { useTranslation } from '@/i18n';

/** "12 sn" / "1 dk 05 sn" in the active locale. */
export function useElapsedLabel(): (elapsedMs: number) => string {
    const { t } = useTranslation('chat');
    return (elapsedMs: number) => {
        const total = Math.floor(elapsedMs / 1000);
        if (total < 60) return t('streamingIndicator.elapsedSeconds', { seconds: total });
        return t('streamingIndicator.elapsedMinutes', {
            minutes: Math.floor(total / 60),
            seconds: String(total % 60).padStart(2, '0'),
        });
    };
}
