import { useState } from 'react';
import { SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { isRemotePage } from '@/config/environment';
import { RemoteAccessDialog } from './RemoteAccessDialog';

/** Access from another device: off until the user turns it on here, on the computer. */
export function RemoteAccessRow() {
  const { t } = useTranslation('settings');
  const [open, setOpen] = useState(false);
  const remote = isRemotePage();
  return (
    <>
      <SettingRow label={t('remote.title')} description={remote ? t('remote.manageOnComputer') : t('remote.description')}>
        <button
          type="button"
          disabled={remote}
          onClick={() => setOpen(true)}
          className="rounded-md border border-border-default px-3 py-2 text-sm hover:bg-surface-overlay disabled:opacity-50"
        >
          {t('remote.open')}
        </button>
      </SettingRow>
      {open && <RemoteAccessDialog onClose={() => setOpen(false)} />}
    </>
  );
}
