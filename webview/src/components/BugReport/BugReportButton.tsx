import { BugAntIcon } from '@heroicons/react/24/outline';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { openBugReport } from './bugReport';

/**
 * The bug at the foot of the rail, beside the user menu: opens the bug report form. Not on a paired
 * device: Outlook on the computer sends the report, and the core refuses it from a device.
 */
export function BugReportButton({ onOpen }: { onOpen?: () => void }) {
  const { t } = useTranslation('shell');
  if (isRemotePage()) return null;
  const label = t('bugReport.button');
  return (
    <button
      type="button"
      data-testid="bug-report-button"
      className={`${ICON_BUTTON_CLASS} h-9 w-9 shrink-0 rounded-[10px]`}
      aria-label={label}
      title={label}
      onClick={() => { openBugReport(); onOpen?.(); }}
    >
      <BugAntIcon width={18} height={18} aria-hidden="true" />
    </button>
  );
}
