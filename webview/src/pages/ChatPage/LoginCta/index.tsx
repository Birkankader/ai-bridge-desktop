import { Cog6ToothIcon } from '@heroicons/react/24/outline';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useTranslation } from '@/i18n';

/** Legacy name retained for callers; office auth errors lead to CLI settings. */
export function LoginCta({ className = '' }: { authFailedAt?: number; className?: string }) {
  const { t } = useTranslation('settings');
  return <button type="button" onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL, { agent: 'claude' }); }}
    className={'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-xs font-medium bg-accent-primary-subtle text-accent-primary hover:bg-surface-hover ' + className}>
    <Cog6ToothIcon className="w-3.5 h-3.5" />{t('office.connectionAction')}
  </button>;
}
