import React, {useEffect, useMemo, useRef, useState} from 'react';
import './streaming.css';
import {ToolWrapper} from "@/pages/ChatPage/message-renderers/ToolRenderers/common";
import {useThinkingExpanded} from '../../contexts/ChatStreamContext';
import {formatThinkingTokens} from '../../utils/formatThinkingTokens';
import {useTranslation} from '@/i18n';
import {useAnimatedThinkingTokens} from '../../hooks/useAnimatedThinkingTokens';
import {useWorkingDirOrNull} from '@/contexts/WorkingDirContext';
import {MessageMarkdown} from './performance/MessageMarkdown';
import {liveThought, thoughtGist} from './thoughtGist';
import {CodeBlockWrapControls} from '@/pages/ChatPage/message-renderers/components/CodeBlockWrapControls';

interface ThinkingStreamingMessageProps {
    thinking: string;
    isStreaming: boolean;
    /** Live cumulative thinking-token estimate (shown only while actively thinking). */
    estimatedTokens?: number;
    /** Wall-clock duration (ms); its presence means the block is done thinking. */
    durationMillis?: number;
    className?: string;
    message?: import('../../types').LoadedMessageDto;
}

/**
 * One thought of the agent: how long it took and, while its text is closed, what it says. A thought
 * still being written shows its last lines as they come, a finished one its closing sentences, so the
 * work can be followed without opening every block. A click on either shows the whole text.
 */
export const ThinkingStreamingMessage: React.FC<ThinkingStreamingMessageProps> = ({
    thinking,
    isStreaming,
    estimatedTokens,
    durationMillis,
    className = '',
    message,
}) => {
    const { t } = useTranslation('chat');
    const [shouldAnimate, setShouldAnimate] = useState(isStreaming);
    const markdownRef = useRef<HTMLDivElement>(null);
    const { isThinkingExpanded, toggleThinkingExpanded } = useThinkingExpanded();
    // Null-safe: reasoning blocks may render without a WorkingDirProvider. Used to
    // resolve relative file-link URLs; absolute links work regardless.
    const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;

    // The block is "still thinking" until its duration is stamped at content_block_stop.
    const isThinking = durationMillis === undefined && isStreaming;
    const seconds = durationMillis === undefined ? 0 : Math.round(durationMillis / 1000);
    const label = durationMillis !== undefined
        ? seconds > 0 ? t('thinking.thoughtFor', { seconds }) : t('thinking.thought')
        : isThinking
            ? t('thinking.thinkingEllipsis')
            : t('thinking.thinking');
    // Live token count is only meaningful while actively thinking. The CLI emits
    // the estimate in coarse steps; animate it toward each target so the count
    // scrolls smoothly (matching the Claude Code extension) instead of jumping.
    const animatedTokens = useAnimatedThinkingTokens(isThinking ? estimatedTokens : undefined);
    const tokenText = formatThinkingTokens(animatedTokens);

    const gist = useMemo(
        () => isThinkingExpanded ? '' : isThinking ? liveThought(thinking) : thoughtGist(thinking),
        [isThinkingExpanded, isThinking, thinking],
    );

    // Handle streaming animation
    useEffect(() => {
        if (isStreaming) {
            setShouldAnimate(true);
        } else {
            // Keep animation for a short period after streaming ends
            const timer = setTimeout(() => setShouldAnimate(false), 300);
            return () => clearTimeout(timer);
        }
    }, [isStreaming]);

    // A finished block that recorded no text, or only blank lines, is an empty shell
    // ("Thought for 0s", or a bare "Thinking" when no duration was stamped); there is
    // nothing to read, so it is not drawn. A block still thinking keeps its one
    // active status, and substantive thinking is always kept.
    if (!thinking.trim() && !isStreaming) return null;

    return (
        <ToolWrapper message={message} className="!mt-0">
            <div className={`workbench-thinking text-text-primary/40 streaming-message ${className}`}>
                <div>
                    <button type="button" className="mb-0.5 cursor-pointer" aria-expanded={isThinkingExpanded} onClick={toggleThinkingExpanded}>
                        <div className="italic text-text-primary/50 flex items-center gap-1">
                            {label}
                            {tokenText && (
                                <span className="not-italic tabular-nums opacity-80">· {tokenText}</span>
                            )}
                        </div>
                        {gist && (
                            <div data-thinking-gist={isThinking ? 'live' : 'done'} dir="auto">
                                <span>{gist}</span>
                            </div>
                        )}
                    </button>

                    <div
                        ref={markdownRef}
                        className={`${isThinkingExpanded ? "" : "hidden"} thinking-message markdown-content ${shouldAnimate ? 'streaming-animate' : ''}`}>
                        <MessageMarkdown content={thinking} isStreaming={isStreaming} workingDirectory={workingDirectory} />
                        <CodeBlockWrapControls containerRef={markdownRef} content={thinking} />
                    </div>
                </div>

            </div>
        </ToolWrapper>
    );
};
