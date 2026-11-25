import { useState } from 'react';
import { SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { RetainedTasksDialog } from './RetainedTasksDialog';
import { Button } from '@/components/Button';

/** Explicit review and deletion of retained child worktree packages. */
export function RetainedTasksRow() {
  const { t } = useTranslation('settings');
  const [open, setOpen] = useState(false);
  return (
    <>
      <SettingRow label={t('retention.title')} description={t('retention.description')}>
        <Button variant="line" size="lg"
          onClick={() => setOpen(true)}
        >
          {t('retention.open')}
        </Button>
      </SettingRow>
      {open && <RetainedTasksDialog onClose={() => setOpen(false)} />}
    </>
  );
}
