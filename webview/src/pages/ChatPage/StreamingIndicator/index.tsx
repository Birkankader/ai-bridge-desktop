import React, { useEffect, useState } from 'react';
import { ELAPSED_VISIBLE_AFTER_MS, ICON_FRAMES, STATIC_GLYPH } from './constants.ts';
import { usePageActivity } from '../performance/usePageActivity';
import { useTranslation } from '@/i18n';
import { useElapsedLabel } from './useElapsedLabel';
import './streamingIndicator.css';

interface StreamingIndicatorProps {
    lowResource?: boolean;
    /** Replaces the default "Thinking" label: the step that runs, or a retry that is pending. */
    label?: string;
    /** Muted text after the label, such as the retry attempt. */
    detail?: string;
    /** Whether to count the time since the indicator appeared. */
    showElapsed?: boolean;
}

/**
 * Shown while Claude is working: a pulsing "Thinking" label, the elapsed time
 * and, when given, a detail such as the retry attempt.
 *
 * A hidden panel renders it still. Low resource mode keeps the label blinking
 * in two steps and skips the glyph animation, so a visible off-screen JCEF
 * panel repaints a few times a second instead of every frame.
 */
export const StreamingIndicator: React.FC<StreamingIndicatorProps> = ({
    lowResource = false,
    label,
    detail,
    showElapsed = true,
}) => {
    const { t } = useTranslation('chat');
    const formatElapsed = useElapsedLabel();
    const active = usePageActivity();
    const animateGlyph = active && !lowResource;
    const [frameIdx, setFrameIdx] = useState(0);
    const [startedAt] = useState(() => Date.now());
    const [now, setNow] = useState(startedAt);

    useEffect(() => {
        if (!animateGlyph) return;
        const interval = setInterval(() => {
            setFrameIdx((prev) => (prev + 1) % ICON_FRAMES.length);
        }, 120);
        return () => clearInterval(interval);
    }, [animateGlyph]);

    // Elapsed time is measured from mount, so a panel that was hidden shows the
    // correct value again as soon as it becomes visible.
    useEffect(() => {
        if (!active || !showElapsed) return;
        setNow(Date.now());
        const interval = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(interval);
    }, [active, showElapsed]);

    const elapsedMs = now - startedAt;
    const text = label ?? t('streamingIndicator.thinking');
    const elapsed = showElapsed && elapsedMs >= ELAPSED_VISIBLE_AFTER_MS ? formatElapsed(elapsedMs) : null;
    const motion = !active ? undefined : lowResource ? 'steps' : 'smooth';

    return (
        <div className="ai-bridge-thinking group pt-2 pb-4 ps-[22px] pe-3" role="status" aria-label={text}>
            <div className="flex items-start gap-3">
                <span aria-hidden="true" className="text-accent-primary mt-[3px] text-caption leading-none select-none w-3 text-center shrink-0">
                    {animateGlyph ? ICON_FRAMES[frameIdx] : STATIC_GLYPH}
                </span>
                <div className="flex-1 min-w-0 flex items-baseline flex-wrap gap-x-2 gap-y-0.5" aria-hidden="true">
                    <span className="ai-bridge-thinking__label min-w-0 break-words text-text-secondary text-base" data-motion={motion}>
                        {text}…
                    </span>
                    {(detail || elapsed) && (
                        <span className="text-text-tertiary text-xs tabular-nums">
                            {[detail, elapsed].filter(Boolean).join(' · ')}
                        </span>
                    )}
                </div>
            </div>
        </div>
    );
};
