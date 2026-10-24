import {useId, useMemo, useState} from 'react';
import {useTranslation} from '@/i18n';
import {stringifyBounded} from '@/api/logging/stringifyBounded';
import type {LoadedMessageDto} from '@/types';
import {ContentBlockType, type ToolUseBlockDto} from '@/dto/message/ContentBlockDto';
import {ToolHeader, ToolWrapper, type ToolStatus} from './ToolRenderers/common';

const PREVIEW_CHARS = 32_000;

/** Prefer this call's original content when a result message holds several calls. */
function rawResult(toolUse: ToolUseBlockDto, result: LoadedMessageDto): unknown {
    const content = result.message?.content;
    if (Array.isArray(content)) {
        const block = content.find(item => item?.type === ContentBlockType.ToolResult && item.tool_use_id === toolUse.id);
        if (block?.type === ContentBlockType.ToolResult) return block.content;
        if (content.length === 1 && content[0]?.type === ContentBlockType.ToolResult) return content[0].content;
    }
    return content ?? result.toolUseResult ?? result;
}

export function ToolRenderFailure({toolUse, toolResult, status, retry}: {
    toolUse: ToolUseBlockDto;
    toolResult?: LoadedMessageDto;
    status: ToolStatus;
    retry: () => void;
}) {
    const {t} = useTranslation('chatTools');
    const outputId = useId();
    const [expanded, setExpanded] = useState(false);
    const [copyState, setCopyState] = useState<'idle' | 'copied' | 'failed'>('idle');
    // No serialization on the normal renderer path, or while this fallback is
    // collapsed. Bound preview work even for enormous structured tool results.
    const preview = useMemo(() => {
        if (!expanded || !toolResult) return null;
        try {
            const raw = rawResult(toolUse, toolResult);
            const text = typeof raw === 'string' ? raw : stringifyBounded(raw, PREVIEW_CHARS) ?? '';
            return {text: text.slice(0, PREVIEW_CHARS), truncated: text.length > PREVIEW_CHARS};
        } catch {
            return {error: true as const};
        }
    }, [expanded, toolUse, toolResult]);

    const copy = async () => {
        if (!toolResult) return;
        try {
            const raw = rawResult(toolUse, toolResult);
            // Full serialization is deliberate only when the user asks to copy.
            await navigator.clipboard.writeText(typeof raw === 'string' ? raw : JSON.stringify(raw, null, 2) ?? '');
            setCopyState('copied');
        } catch {
            setCopyState('failed');
        }
    };
    const actionClass = 'rounded px-2 py-1 text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-current';

    return (
        <ToolWrapper>
            <ToolHeader name={toolUse.name} description={t(`renderFailure.status.${status}`)} />
            <p role="status" className="mt-1 text-[0.8461rem] text-text-secondary">{t('renderFailure.message')}</p>
            <div className="mt-2 flex flex-wrap gap-1 text-[0.8461rem]">
                <button type="button" className={actionClass} onClick={retry}>{t('renderFailure.retry')}</button>
                {toolResult && <>
                    <button type="button" className={actionClass} aria-expanded={expanded} aria-controls={outputId}
                        onClick={() => setExpanded(value => !value)}>
                        {t(expanded ? 'renderFailure.hideRaw' : 'renderFailure.showRaw')}
                    </button>
                    <button type="button" className={actionClass} onClick={() => void copy()}>{t('renderFailure.copyRaw')}</button>
                </>}
            </div>
            {copyState !== 'idle' && <p role="status" className="mt-1 text-[0.8461rem] text-text-secondary">
                {t(copyState === 'copied' ? 'renderFailure.copied' : 'renderFailure.copyFailed')}
            </p>}
            {expanded && <div id={outputId} className="mt-2">
                {preview && 'error' in preview ? <p role="status">{t('renderFailure.unreadable')}</p> : <>
                    <pre dir="ltr" tabIndex={0} aria-label={t('renderFailure.rawLabel')}
                        className="max-h-64 overflow-auto rounded border border-border-subtle bg-surface-hover p-2 text-[0.8461rem] whitespace-pre-wrap break-words">
                        {preview?.text || t('renderFailure.empty')}
                    </pre>
                    {preview?.truncated && <p className="mt-1 text-[0.8461rem] text-text-secondary">{t('renderFailure.truncated')}</p>}
                </>}
            </div>}
        </ToolWrapper>
    );
}
