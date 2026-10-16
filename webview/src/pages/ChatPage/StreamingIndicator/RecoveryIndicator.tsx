import React, { useEffect, useState } from 'react';
import type { ApiRecoveryStatus } from '@/hooks/useChatStream';
import { useTranslation } from '@/i18n';
import { usePageActivity } from '../performance/usePageActivity';
import { StreamingIndicator } from './index';

const WAITING_KEYS = { network: 'network', server: 'server', rate: 'rate' } as const;

/**
 * What automatic recovery is doing between attempts, shown where the reply
 * continues: what went wrong, when the next attempt starts and which attempt
 * it is. One line, so a temporary failure never covers the conversation.
 */
export const RecoveryIndicator: React.FC<{ status: ApiRecoveryStatus; lowResource?: boolean }> = ({ status, lowResource }) => {
    const { t } = useTranslation('chat');
    const active = usePageActivity();
    const [now, setNow] = useState(() => Date.now());
    const counting = status.phase === 'waiting' && status.retryAt !== undefined;

    useEffect(() => {
        if (!active || !counting) return;
        setNow(Date.now());
        const interval = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(interval);
    }, [active, counting, status.retryAt]);

    const seconds = status.retryAt !== undefined ? Math.max(0, Math.ceil((status.retryAt - now) / 1000)) : 0;
    const waitingKey = status.kind && status.kind in WAITING_KEYS
        ? WAITING_KEYS[status.kind as keyof typeof WAITING_KEYS] : 'generic';
    const label = status.phase === 'compacting' ? t('apiRecovery.compacting')
        : status.phase === 'continuing' ? t('apiRecovery.continuing')
        : t(`apiRecovery.waiting.${waitingKey}`, { seconds });
    const detail = status.maxAttempts
        ? t('apiRecovery.attempt', { attempt: status.attempt, max: status.maxAttempts })
        : undefined;

    return <StreamingIndicator lowResource={lowResource} label={label} detail={detail} showElapsed={false} />;
};
