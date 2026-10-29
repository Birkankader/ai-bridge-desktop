import { useState } from 'react';
import { SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { RetainedTasksDialog } from './RetainedTasksDialog';

/** Explicit review and deletion of retained child worktree packages. */
export function RetainedTasksRow() {
  const { t } = useTranslation('settings');
  const [open, setOpen] = useState(false);
  return (
    <>
      <SettingRow label={t('retention.title')} description={t('retention.description')}>
        <button
          type="button"
          onClick={() => setOpen(true)}
          className="rounded-md border border-border-default px-3 py-2 text-sm hover:bg-surface-overlay"
        >
          {t('retention.open')}
        </button>
      </SettingRow>
      {open && <RetainedTasksDialog onClose={() => setOpen(false)} />}
    </>
  );
}
