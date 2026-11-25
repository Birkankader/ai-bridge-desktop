import { useState } from 'react';
import { SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { isRemotePage } from '@/config/environment';
import { RemoteAccessDialog } from './RemoteAccessDialog';
import { Button } from '@/components/Button';

/** Access from another device: off until the user turns it on here, on the computer. */
export function RemoteAccessRow() {
  const { t } = useTranslation('settings');
  const [open, setOpen] = useState(false);
  const remote = isRemotePage();
  return (
    <>
      <SettingRow label={t('remote.title')} description={remote ? t('remote.manageOnComputer') : t('remote.description')}>
        <Button variant="line" size="lg"
          disabled={remote}
          onClick={() => setOpen(true)}
        >
          {t('remote.open')}
        </Button>
      </SettingRow>
      {open && <RemoteAccessDialog onClose={() => setOpen(false)} />}
    </>
  );
}
