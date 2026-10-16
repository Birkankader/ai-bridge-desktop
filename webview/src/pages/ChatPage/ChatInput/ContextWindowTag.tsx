import Tippy from '@tippyjs/react/headless';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { calculateContextWindowPercent } from '@/utils/contextWindow';
import { useTranslation } from '@/i18n';

/**
 * How full the context window is. A reading, not a control: it used to compact
 * the conversation on click, which was tolerable only while it hid behind the
 * toolbar's options toggle. Always on show, a stray click would compact;
 * `/compact` does that on purpose.
 */
export function ContextWindowTag() {
  const { t } = useTranslation('chat');
  const { contextWindowUsage } = useChatStreamContext();

  if (!contextWindowUsage) return null;

  const { totalTokens, contextWindow, maxOutputTokens } = contextWindowUsage;
  // Until the real contextWindow has arrived (right after session load, before the first result),
  // draw no gauge rather than show an inaccurate usage against an arbitrary baseline (same behavior as Cursor).
  if (contextWindow <= 0) return null;

  const percent = calculateContextWindowPercent(totalTokens, contextWindow, maxOutputTokens);
  const remaining = 100 - percent;

  return (
    <Tippy
      placement="top"
      render={(attrs) => (
        <div
          className="bg-surface-overlay border border-border-default rounded-md px-3 py-2 text-xs text-text-primary shadow-lg max-w-[240px]"
          {...attrs}
        >
          <p>{t('chatInput.contextWindow.remaining', { percent: remaining })}</p>
          <p className="text-text-secondary mt-1 text-[0.7692rem]">
            {t('chatInput.contextWindow.tokensUsed', { tokens: totalTokens.toLocaleString() })}
          </p>
          <p className="text-text-secondary mt-1 text-[0.7692rem]">{t('chatInput.contextWindow.compactHint')}</p>
        </div>
      )}
    >
      <div className="flex items-center max-xs:hidden px-2 py-[2px] text-[0.8461rem] font-medium text-text-tertiary whitespace-nowrap">
        {t('chatInput.contextWindow.used', { percent })}
      </div>
    </Tippy>
  );
}
