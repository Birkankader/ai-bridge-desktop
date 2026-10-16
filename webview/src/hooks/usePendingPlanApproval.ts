import { usePendingToolRequests } from './usePendingToolRequests';

export interface PendingPlanApproval {
  sessionId?: string;
  controlRequestId: string;
  toolUseId: string;
  input: Record<string, unknown>;
  status?: 'sending' | 'held';
  error?: string;
}

const acceptsPlan = (name: string) => name === 'ExitPlanMode';

export function usePendingPlanApproval() {
  return usePendingToolRequests(acceptsPlan);
}
