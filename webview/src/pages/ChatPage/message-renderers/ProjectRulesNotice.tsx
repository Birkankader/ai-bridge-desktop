import { useBridge } from '@/hooks/useBridge';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/**
 * The first built-in turn in a folder: its rule files are part of the prompt from the first message, so
 * this says which ones and lets the user read them. Nothing here blocks or changes what is loaded.
 */
export function ProjectRulesNotice({ files }: { files: readonly string[] }) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const { workingDirectory } = useSessionContext();
  return (
    <p data-project-rules-notice role="status" className="my-2 text-xs text-text-tertiary">
      {t('projectRules.notice')}{' '}
      {files.map((file, index) => (
        <span key={file}>
          {index > 0 && ', '}
          <button
            type="button"
            title={file}
            className="text-text-link hover:underline"
            onClick={() => void send(MessageType.OPEN_FILE, { filePath: file, workingDir: workingDirectory })}
          >
            {fileName(file)}
          </button>
        </span>
      ))}
    </p>
  );
}
