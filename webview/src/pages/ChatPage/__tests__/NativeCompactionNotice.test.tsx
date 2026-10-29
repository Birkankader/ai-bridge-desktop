import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';
import { projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import { i18n } from '@/i18n';

afterEach(cleanup);
describe('native compaction notice', () => {
  it('renders a separate expandable summary from durable history with byte measurements', async () => {
    const rows = projectNativeHistory([{ schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId: 'c', seq: 20, timestamp: '2026-10-28',
      event: { type: 'compaction_committed', compactionId: 'c', sourceHeadSeq: 18, coveredThroughSeq: 8, previousCompactionId: null,
        sourceContextSha256: 'hash', summary: 'Keep the chosen gateway and pending tests.', beforeContextJsonBytes: 12000,
        afterContextJsonBytes: 3000, compactedTurnCount: 3, retainedTurnCount: 2 } }]);
    render(<SystemMessageRenderer message={rows.find(row => row.nativeCompaction)!} />);
    expect(screen.getByRole('status')).toHaveTextContent(i18n.t('compaction.notice', { ns: 'chat' }));
    expect(screen.getByText(/12[,.]000 → 3[,.]000 bytes/)).toBeVisible();
    expect(screen.getByText('Keep the chosen gateway and pending tests.')).not.toBeVisible();
    await userEvent.setup().click(screen.getByText(i18n.t('compaction.summary', { ns: 'chat' })));
    expect(screen.getByText('Keep the chosen gateway and pending tests.')).toBeVisible();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
  it('labels an automatic compaction caused by a provider overflow', () => {
    const rows = projectNativeHistory([{ schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId: 'c', seq: 20, timestamp: '2026-10-28',
      event: { type: 'compaction_committed', compactionId: 'c', sourceHeadSeq: 18, coveredThroughSeq: 8, previousCompactionId: null,
        sourceContextSha256: 'hash', summary: 'Kept.', beforeContextJsonBytes: 12000, afterContextJsonBytes: 3000,
        compactedTurnCount: 3, retainedTurnCount: 2, trigger: 'automatic' } }]);
    render(<SystemMessageRenderer message={rows.find(row => row.nativeCompaction)!} />);
    expect(screen.getByRole('status')).toHaveTextContent(i18n.t('compaction.noticeAutomatic', { ns: 'chat' }));
    expect(screen.queryByText(i18n.t('compaction.notice', { ns: 'chat' }))).not.toBeInTheDocument();
  });
});
