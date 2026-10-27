import { XMarkIcon, ArrowLeftIcon } from '@heroicons/react/24/outline';
import { useCloseSettings } from './useCloseSettings';
import { useRouter } from '@/router';
import { WorkbenchMark } from '@/components/WorkbenchMark';
import { useTranslation } from '@/i18n';
import type { SettingsCategory } from './catalog';

export function SettingsHeader({ category }: { category: SettingsCategory }) {
  const { goBack } = useRouter();
  const onClose = useCloseSettings();
  const { t } = useTranslation('settings');

  return (
    <header className="workbench-settings-header flex items-center justify-between gap-2 px-4 py-4 xs:px-2 xs:py-1 border-b border-border-default">
      <button
        type="button"
        onClick={() => goBack()}
        className="hidden xs:inline-block p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover transition-colors"
        title={t('layout.back')}
      >
        <ArrowLeftIcon className="w-6 h-6 xs:w-4 xs:h-4 rtl:-scale-x-100" />
      </button>
      <div className="workbench-settings-breadcrumb">
        <WorkbenchMark />
        <span>{t('layout.title')}</span><span aria-hidden="true">/</span>
        <h1>{t(category.label)}</h1>
      </div>
      <button
        type="button"
        onClick={onClose}
        className="p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover transition-colors"
        title={t('layout.close')}
      >
        <XMarkIcon className="w-6 h-6 xs:w-4 xs:h-4" />
      </button>
    </header>
  );
}
