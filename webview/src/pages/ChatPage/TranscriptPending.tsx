import { useTranslation } from '@/i18n';
import './transcriptPending.css';

/** The lines of one send and its reply, as wide as such lines usually are. */
const REPLIES = [['92%', '78%', '85%'], ['88%', '64%'], ['94%', '81%', '70%', '38%']];

/**
 * Where a chat's messages will stand while they are read from the disk and this window kept nothing of
 * them. Never the welcome: that chat is not empty. It shows only when the reading takes long enough to
 * be noticed (`transcriptPending.css`), so a chat that comes at once does not flicker.
 */
export function TranscriptPending() {
  const { t } = useTranslation('chat');
  return (
    <div className="transcript-pending mt-auto w-full px-4 pb-6" role="status" aria-label={t('chatMessageArea.loadingChat')}>
      {REPLIES.map((lines, index) => (
        <div key={index} aria-hidden="true" className="mt-9">
          <span className="ms-auto block h-9 w-[38%] rounded-[14px] bg-surface-hover" />
          {lines.map((width, line) => (
            <span key={line} className="mt-3.5 block h-3 rounded-full bg-surface-hover" style={{ width }} />
          ))}
        </div>
      ))}
    </div>
  );
}
