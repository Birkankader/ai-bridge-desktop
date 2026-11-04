import { useCallback, useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

interface ProjectCommand {
  command: string;
  sha256: string;
  trusted: boolean;
}

interface TrustAnswer {
  status?: string;
  error?: string;
  fileSuggestion?: ProjectCommand | null;
}

/**
 * The project tab's view of the project's own `fileSuggestion` command (B1): what its
 * `.claude/settings*.json` name, whether the user trusted exactly that text for this project, and
 * Trust or Stop trusting. Nothing is drawn for a project that names none.
 */
export function ProjectFileSuggestionTrust() {
  const { t } = useTranslation('settings');
  const { send } = useBridgeContext();
  const { workingDirectory } = useWorkingDir();
  const [project, setProject] = useState<ProjectCommand | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const show = useCallback((answer: TrustAnswer | undefined) => {
    if (answer?.status === 'ok') {
      setProject(answer.fileSuggestion ?? null);
      setError(null);
    } else {
      setError(answer?.error ?? t('general.fileSuggestion.project.failed'));
    }
  }, [t]);

  useEffect(() => {
    if (!workingDirectory) return;
    let current = true;
    send<TrustAnswer>(MessageType.GET_FILE_SUGGESTION_TRUST, { workingDir: workingDirectory })
      .then(answer => { if (current) show(answer); })
      .catch(() => { if (current) setError(t('general.fileSuggestion.project.failed')); });
    return () => { current = false; };
  }, [send, show, t, workingDirectory]);

  if (!workingDirectory || (!project && !error)) return null;

  const update = async (trusted: boolean) => {
    if (!project) return;
    setBusy(true);
    try {
      show(await send<TrustAnswer>(MessageType.UPDATE_FILE_SUGGESTION_TRUST, {
        workingDir: workingDirectory,
        sha256: project.sha256,
        trusted,
      }));
    } catch {
      setError(t('general.fileSuggestion.project.failed'));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex w-72 flex-col gap-1.5 text-[0.923rem]">
      {project && (
        <>
          <div className="text-text-secondary">
            {t(project.trusted ? 'general.fileSuggestion.project.trusted' : 'general.fileSuggestion.project.untrusted')}
          </div>
          <code className="block break-all rounded-md bg-surface-overlay px-2 py-1 font-mono text-text-primary">{project.command}</code>
          <div>
            <button
              type="button"
              disabled={busy}
              onClick={() => { void update(!project.trusted); }}
              className="rounded-md border border-border-default px-2.5 py-1 text-text-primary hover:bg-surface-hover disabled:opacity-50"
            >
              {t(project.trusted ? 'general.fileSuggestion.project.stopTrusting' : 'general.fileSuggestion.project.trust')}
            </button>
          </div>
        </>
      )}
      {error && <div role="alert" className="text-state-error-fg">{error}</div>}
    </div>
  );
}
