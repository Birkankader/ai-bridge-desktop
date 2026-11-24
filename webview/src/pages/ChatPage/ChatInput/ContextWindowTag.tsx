import Tippy from '@tippyjs/react/headless';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { calculateContextWindowPercent } from '@/utils/contextWindow';
import { useTranslation } from '@/i18n';
import type { ContextBreakdown } from '@/hooks/chatStream/types';
import { requestConversationTool, useConversationTools } from '@/components/ConversationTools/ConversationToolsHost';

/**
 * How full the context window is. The gauge itself never compacts: it used to on click, and a
 * stray click would. Its details open on hover and on focus, so a keyboard reaches them too, and in
 * a built-in chat they hold "Summarize now", which opens the compaction preview; `/compact` does it
 * from the composer.
 */
export function ContextWindowTag() {
  const { t } = useTranslation('chat');
  const { contextWindowUsage } = useChatStreamContext();
  const { compaction } = useConversationTools();

  if (!contextWindowUsage) return null;

  const { totalTokens, contextWindow, maxOutputTokens, cachedPromptTokens, breakdown, turnsLeft, compactAt } = contextWindowUsage;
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
  // Where the summary starts, when the core said: the working budget or 75% of the window.
  const towardSummary = compactAt ? Math.max(0, Math.min(100, Math.round((totalTokens / compactAt) * 100))) : null;

  return (
    <Tippy
      placement="top"
      interactive
      render={(attrs) => (
        <div
          className="bg-surface-overlay border border-border-default rounded-md px-3 py-2 text-xs text-text-primary shadow-lg max-w-[280px]"
          {...attrs}
        >
          <p>{compactAt && towardSummary !== null
            ? t('chatInput.contextWindow.summaryAt', { tokens: compactAt.toLocaleString(), percent: towardSummary })
            : t('chatInput.contextWindow.remaining', { percent: remaining })}</p>
          {turnsLeft !== undefined && (
            <p className="mt-1">
              {turnsLeft === 0
                ? t('chatInput.contextWindow.turnsLeftNone')
                : t('chatInput.contextWindow.turnsLeft', { count: turnsLeft })}
            </p>
          )}
          <p className="text-text-secondary mt-1 text-2xs">
            {t('chatInput.contextWindow.tokensUsed', { tokens: totalTokens.toLocaleString() })}
          </p>
          {cachePercent !== null && (
            <p className="text-text-secondary mt-1 text-2xs">
              {t('chatInput.contextWindow.cacheShare', { percent: cachePercent })}
            </p>
          )}
          {breakdown && <ContextParts breakdown={breakdown} />}
          {compaction
            ? (
              <button type="button" onClick={() => requestConversationTool('compaction')}
                className="mt-2 rounded border border-border-default px-2 py-1 text-2xs text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus">
                {t('chatInput.contextWindow.summarizeNow')}
              </button>
            )
            : <p className="text-text-secondary mt-1 text-2xs">{t('chatInput.contextWindow.compactHint')}</p>}
        </div>
      )}
    >
      {/* A button so the keyboard can reach the details; pressing it only shows them. */}
      <button
        type="button"
        aria-label={cachePercent === null
          ? usedLabel
          : `${usedLabel}, ${t('chatInput.contextWindow.cacheShort', { percent: cachePercent })}`}
        className="flex h-7 items-center gap-1.5 whitespace-nowrap rounded px-2 text-body-sm tabular-nums text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        <ContextRing percent={percent} />
        <span aria-hidden="true">{`${percent}%`}</span>
        {cachePercent !== null && (
          // A narrow composer keeps the gauge and drops only this.
          <span aria-hidden="true" className="text-caption text-text-tertiary max-xs:hidden">
            {t('chatInput.contextWindow.cacheShort', { percent: cachePercent })}
          </span>
        )}
      </button>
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
    <div className="mt-2 border-t border-border-subtle pt-2 text-2xs">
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
