import { OPEN_FOLDER_EVENT, OPEN_FOLDERLESS_CHAT_EVENT } from '@/components/AppShell/railState';
import { useSettings } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';

export function ProjectUnavailable() {
  const { t } = useTranslation('chat');
  const { projectError } = useSettings();
  const path = useWorkingDirOrNull()?.workingDirectory;
  return (
    <div role="alert" className="flex w-full flex-wrap items-center gap-x-4 gap-y-1 bg-state-warning-bg px-3 py-2 text-sm text-state-warning-fg">
      <span className="min-w-0 break-all">{t('missingFolder.label')} <bdi>{path}</bdi></span>
      <button type="button" className="underline" onClick={() => window.dispatchEvent(new Event(OPEN_FOLDER_EVENT))}>
        {t('missingFolder.choose')}
      </button>
      <button type="button" className="underline" onClick={() => window.dispatchEvent(new Event(OPEN_FOLDERLESS_CHAT_EVENT))}>
        {t('missingFolder.chat')}
      </button>
      <details className="break-all text-xs">
        <summary className="cursor-pointer">{t('missingFolder.details')}</summary>
        <bdi>{projectError}</bdi>
      </details>
    </div>
  );
}
