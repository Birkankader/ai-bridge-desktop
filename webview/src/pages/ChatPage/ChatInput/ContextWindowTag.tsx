import Tippy from '@tippyjs/react/headless';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { calculateContextWindowPercent } from '@/utils/contextWindow';
import { useTranslation } from '@/i18n';
import type { ContextBreakdown } from '@/hooks/chatStream/types';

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

  const { totalTokens, contextWindow, maxOutputTokens, cachedPromptTokens, breakdown, turnsLeft } = contextWindowUsage;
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
          className="bg-surface-overlay border border-border-default rounded-md px-3 py-2 text-xs text-text-primary shadow-lg max-w-[280px]"
          {...attrs}
        >
          <p>{t('chatInput.contextWindow.remaining', { percent: remaining })}</p>
          {turnsLeft !== undefined && (
            <p className="mt-1">
              {turnsLeft === 0
                ? t('chatInput.contextWindow.turnsLeftNone')
                : t('chatInput.contextWindow.turnsLeft', { count: turnsLeft })}
            </p>
          )}
          <p className="text-text-secondary mt-1 text-[0.7692rem]">
            {t('chatInput.contextWindow.tokensUsed', { tokens: totalTokens.toLocaleString() })}
          </p>
          {cachePercent !== null && (
            <p className="text-text-secondary mt-1 text-[0.7692rem]">
              {t('chatInput.contextWindow.cacheShare', { percent: cachePercent })}
            </p>
          )}
          {breakdown && <ContextParts breakdown={breakdown} />}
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

/**
 * What the last prompt was made of: one row per part with its share as a bar of its own, so no
 * part has to be told apart by colour. The core splits the provider's count by size, so the rows
 * are estimates that add up to the measured total.
 */
function ContextParts({ breakdown }: { breakdown: ContextBreakdown }) {
  const { t } = useTranslation('chat');
  const total = breakdown.parts.reduce((sum, part) => sum + part.tokens, 0);
  if (total <= 0) return null;
  return (
    <div className="mt-2 border-t border-border-subtle pt-2 text-[0.7692rem]">
      <p className="text-text-secondary">{t('chatInput.contextWindow.partsHeading')}</p>
      <ul className="mt-1 space-y-1" aria-label={t('chatInput.contextWindow.partsHeading')}>
        {breakdown.parts.map(part => {
          const share = Math.round((part.tokens / total) * 100);
          return (
            <li key={part.id}>
              <div className="flex items-baseline justify-between gap-3">
                <span>{t(`chatInput.contextWindow.part.${part.id}`)}</span>
                <span className="tabular-nums text-text-secondary">
                  {t('chatInput.contextWindow.partTokens', { tokens: part.tokens.toLocaleString(), percent: share })}
                </span>
              </div>
              <div className="mt-0.5 h-1 rounded-full bg-border-subtle" aria-hidden="true">
                <div className="h-1 rounded-full bg-accent-primary" style={{ width: `${Math.max(share, part.tokens > 0 ? 1 : 0)}%` }} />
              </div>
            </li>
          );
        })}
      </ul>
      {breakdown.images > 0 && (
        <p className="mt-1 text-text-secondary">{t('chatInput.contextWindow.images', { count: breakdown.images })}</p>
      )}
    </div>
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
