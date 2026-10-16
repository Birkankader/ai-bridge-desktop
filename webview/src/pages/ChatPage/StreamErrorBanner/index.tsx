import { useChatStreamContext } from '../../../contexts/ChatStreamContext';
import {isSessionConflict, SessionConflictErrorBanner} from "./SessionConflictErrorBanner.tsx";
import {DefaultErrorBanner} from "./DefaultErrorBanner.tsx";
import {AuthDiagnosisBanner} from "./AuthDiagnosisBanner.tsx";
import {ApiRecoveryStoppedBanner} from "./ApiRecoveryStoppedBanner.tsx";
import { ApiRecoveryStoppedError } from '@/hooks/apiRecoveryStoppedError';

export const StreamErrorBanner = () => {
  const { error, authDiagnosis, clearError } = useChatStreamContext();

  if (!error) return null;

  if (isSessionConflict(error)) return <SessionConflictErrorBanner />;

  if (error instanceof ApiRecoveryStoppedError) return <ApiRecoveryStoppedBanner error={error} />;

  // Fallback: undefined error
  return (
    <>
      <DefaultErrorBanner error={error} onDismiss={clearError} />
      {authDiagnosis && <AuthDiagnosisBanner envApiKeys={authDiagnosis.envApiKeys} />}
    </>
  );
};
