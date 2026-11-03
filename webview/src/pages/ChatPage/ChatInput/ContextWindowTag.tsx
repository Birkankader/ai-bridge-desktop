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

  const { totalTokens, contextWindow, maxOutputTokens, cachedPromptTokens } = contextWindowUsage;
  // Until the real contextWindow has arrived (right after session load, before the first result),
  // draw no gauge rather than show an inaccurate usage against an arbitrary baseline (same behavior as Cursor).
  if (contextWindow <= 0) return null;

  const percent = calculateContextWindowPercent(totalTokens, contextWindow, maxOutputTokens);
  const remaining = 100 - percent;
  // A provider that says nothing about a cache shows nothing; one that reports zero shows 0%.
  const cachePercent = cachedPromptTokens !== undefined && totalTokens > 0
    ? Math.min(100, Math.round((cachedPromptTokens / totalTokens) * 100))
    : null;
  const usedLabel = t('chatInput.contextWindow.used', { percent });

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
          {cachePercent !== null && (
            <p className="text-text-secondary mt-1 text-[0.7692rem]">
              {t('chatInput.contextWindow.cacheShare', { percent: cachePercent })}
            </p>
          )}
          <p className="text-text-secondary mt-1 text-[0.7692rem]">{t('chatInput.contextWindow.compactHint')}</p>
        </div>
      )}
    >
      <div
        role="img"
        aria-label={cachePercent === null
          ? usedLabel
          : `${usedLabel}, ${t('chatInput.contextWindow.cacheShort', { percent: cachePercent })}`}
        className="flex h-7 items-center gap-1.5 whitespace-nowrap px-2 text-[0.9615rem] tabular-nums text-text-secondary max-xs:hidden"
      >
        <ContextRing percent={percent} />
        <span aria-hidden="true">{`${percent}%`}</span>
        {cachePercent !== null && (
          <span aria-hidden="true" className="text-[0.8461rem] text-text-tertiary">
            {t('chatInput.contextWindow.cacheShort', { percent: cachePercent })}
          </span>
        )}
      </div>
    </Tippy>
  );
}

/** How full the context is, as a ring: a track and an arc of the used share (board 2A). */
function ContextRing({ percent }: { percent: number }) {
  const radius = 6;
  const circumference = 2 * Math.PI * radius;
  const used = Math.max(0, Math.min(100, percent));
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" className="shrink-0">
      <circle cx="8" cy="8" r={radius} stroke="rgb(var(--border-default-rgb))" strokeWidth="2" />
      <circle
        cx="8" cy="8" r={radius}
        stroke="rgb(var(--accent-primary-rgb))" strokeWidth="2"
        strokeDasharray={`${(circumference * used) / 100} ${circumference}`}
        transform="rotate(-90 8 8)"
      />
    </svg>
  );
}
