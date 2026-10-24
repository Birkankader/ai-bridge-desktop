import React, { useEffect, useState } from 'react';
import type { ApiRetryStatus } from '@/hooks/useChatStream';
import { classifyApiFailure } from '@/shared';
import { useTranslation } from '@/i18n';
import { usePageActivity } from '../performance/usePageActivity';
import { API_RETRY_VISIBLE_AFTER_MS } from './constants';
import { StreamingIndicator } from './index';

const LABEL_KEYS = { network: 'network', server: 'server', rate: 'rate' } as const;

/**
 * The thinking indicator, which also says when the CLI is retrying a failed
 * API request. The CLI keeps trying on its own and reports each attempt only
 * with `system/api_retry`, so the chat used to say "Thinking" for as long as
 * the API kept failing. A blip a retry clears quickly is not announced; once
 * retrying has gone on for a while the line says what failed, which attempt
 * this is and when the next one starts, while the CLI goes on trying.
 *
 * Rendered in place of the plain indicator for the whole reply, so the
 * elapsed time carries on when retrying starts or ends.
 */
export const ApiRetryIndicator: React.FC<{ retry: ApiRetryStatus | null; lowResource?: boolean; label?: string }> = ({
    retry,
    lowResource,
    label,
}) => {
    const { t } = useTranslation('chat');
    const active = usePageActivity();
    const [now, setNow] = useState(() => Date.now());

    useEffect(() => {
        if (!active || !retry) return;
        setNow(Date.now());
        const interval = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(interval);
    }, [active, retry]);

    if (!retry || now - retry.since < API_RETRY_VISIBLE_AFTER_MS) {
        return <StreamingIndicator lowResource={lowResource} label={label} />;
    }

    const { event } = retry;
    const status = typeof event.error_status === 'number' ? event.error_status : undefined;
    const error = typeof event.error === 'string' ? event.error : '';
    const kind = classifyApiFailure(error, undefined, status);
    const key = kind && kind in LABEL_KEYS ? LABEL_KEYS[kind as keyof typeof LABEL_KEYS] : 'generic';
    const attempt = typeof event.attempt === 'number' ? event.attempt : undefined;
    const max = typeof event.max_retries === 'number' ? event.max_retries : undefined;
    const delay = typeof event.retry_delay_ms === 'number' ? event.retry_delay_ms : 0;
    const seconds = Math.ceil((retry.receivedAt + delay - now) / 1000);
    const detail = [
        [status, error].filter(Boolean).join(' '),
        attempt !== undefined && max !== undefined ? t('apiRecovery.attempt', { attempt, max }) : null,
        seconds > 0 ? t('apiRetry.nextIn', { seconds }) : null,
    ].filter(Boolean).join(' · ');

    return <StreamingIndicator lowResource={lowResource} label={t(`apiRetry.label.${key}`)} detail={detail || undefined} />;
};
