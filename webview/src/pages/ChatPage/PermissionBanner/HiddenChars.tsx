import { useTranslation } from '@/i18n';
import { hiddenCharNames, splitHiddenChars } from '@/utils/hiddenChars';

/** [text] with its hidden characters drawn as marked `\uXXXX` escapes. Plain text has one part. */
export function VisibleText({ text }: { text: string }) {
  return <>{splitHiddenChars(text).map((part, index) => part.hidden
    ? <mark key={index} data-hidden-char className="rounded-sm bg-state-warning-bg px-0.5 text-state-warning-fg">{part.text}</mark>
    : part.text)}</>;
}

/** The card's warning that what it shows holds characters a reader could not otherwise see. */
export function HiddenCharsWarning({ texts }: { texts: readonly string[] }) {
  const { t } = useTranslation('chat');
  const names = hiddenCharNames(texts);
  if (names.length === 0) return null;
  return (
    <p role="alert" data-hidden-chars-warning className="m-0 mb-2 rounded border border-state-warning-fg bg-state-warning-bg px-2 py-1.5 text-xs text-state-warning-fg">
      {t('permissionBanner.hiddenChars', { names: names.join(', ') })}
    </p>
  );
}
