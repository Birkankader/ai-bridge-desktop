import { useEffect, useState } from 'react';
import { BugReportDialog } from './BugReportDialog';
import { OPEN_BUG_REPORT_EVENT } from './bugReport';

/**
 * Shows the bug report form on `openBugReport()`. Mounted once in the app shell, so the rail's
 * button and the command palette open the same form on every page.
 */
export function BugReportHost() {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const show = () => setOpen(true);
    window.addEventListener(OPEN_BUG_REPORT_EVENT, show);
    return () => window.removeEventListener(OPEN_BUG_REPORT_EVENT, show);
  }, []);

  return open ? <BugReportDialog onClose={() => setOpen(false)} /> : null;
}
