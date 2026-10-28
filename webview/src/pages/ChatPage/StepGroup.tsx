import type { ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import type { LoadedMessageDto } from '@/types';
import { StepGroupContext } from './message-renderers/ToolRenderers/common';
import { EntryFrame } from './EntryFrame';

interface Props {
  /** The first message of the run: its time stamps the card. */
  first: LoadedMessageDto;
  stepCount: number;
  children: ReactNode;
}

/**
 * Consecutive tool steps as one card (board 2A): hairlines between the lines,
 * and "N steps" in the gutter. The rows inside are ordinary message rows; the
 * context tells each step it is a member, so it draws no border of its own.
 */
export function StepGroup({ first, stepCount, children }: Props) {
  const { t } = useTranslation('chat');
  return (
    <EntryFrame timestamp={first.timestamp} label={t('entry.steps', { count: stepCount })}>
      <div data-step-group className="my-1.5 overflow-hidden rounded-[10px] border border-border-default bg-surface-raised">
        <StepGroupContext.Provider value>{children}</StepGroupContext.Provider>
      </div>
    </EntryFrame>
  );
}
