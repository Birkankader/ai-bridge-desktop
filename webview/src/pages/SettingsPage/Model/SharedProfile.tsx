import { useTranslation } from '@/i18n';
import { useShowGlobalScope } from '../common/useShowGlobalScope';
import { NativeConnectionTitle } from './NativeConnectionTitle';

export function SharedProfile() {
  const { t } = useTranslation('settings');
  const showGlobalScope = useShowGlobalScope();
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border-default bg-surface-raised p-4">
      <div>
        <p className="text-sm font-medium"><NativeConnectionTitle /></p>
        <p className="text-xs text-text-secondary">{t('navigation.shared')}</p>
      </div>
      {showGlobalScope && <button type="button" className="rounded px-2 py-1 text-sm text-text-link hover:bg-surface-hover" onClick={showGlobalScope}>
        {t('navigation.edit')}
      </button>}
    </div>
  );
}
