import { useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import { BugReportDialog } from './BugReportDialog';
import { OPEN_BUG_REPORT_EVENT, type BugReportTarget } from './bugReport';

/**
 * Shows the bug report form on `openBugReport()`. Mounted once in the app shell, so the rail's
 * button and the command palette open the same form on every page. It asks the core first where the
 * report will go, because a public issue takes no files and no logs.
 */
export function BugReportHost() {
  const { send } = useBridge();
  const [target, setTarget] = useState<BugReportTarget | null>(null);

  useEffect(() => {
    const show = () => {
      void send<{ target?: BugReportTarget }>(MessageType.GET_BUG_REPORT_TARGET, {}).then(
        (answer) => setTarget(answer.target === 'mail' ? 'mail' : 'issue'),
        () => setTarget('issue'),
      );
    };
    window.addEventListener(OPEN_BUG_REPORT_EVENT, show);
    return () => window.removeEventListener(OPEN_BUG_REPORT_EVENT, show);
  }, [send]);

  return target ? <BugReportDialog target={target} onClose={() => setTarget(null)} /> : null;
}
