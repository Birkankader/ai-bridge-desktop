import type { ApiFailureKind } from '@/shared';

/**
 * Automatic recovery retried a temporary API failure as often as its budget
 * allows and the failure persists. The conversation is intact, so the banner
 * offers to continue it instead of showing the backend's text.
 */
export class ApiRecoveryStoppedError extends Error {
  readonly kind: ApiFailureKind;

  constructor(message: string, kind: ApiFailureKind) {
    super(message);
    this.name = 'ApiRecoveryStoppedError';
    this.kind = kind;
  }
}
