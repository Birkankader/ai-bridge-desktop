import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { useShowGlobalScope } from './useShowGlobalScope';

/**
 * Under what "This project" shows of a page: that the page has more, which is one value for all
 * projects, and the way to it. `rest` is false when the project has nothing of its own here.
 */
export function AllProjectsNote({ rest }: { rest: boolean }) {
  const { t } = useTranslation('settings');
  const showGlobal = useShowGlobalScope();
  const edit = () => {
    showGlobal?.();
    // The button goes with this view; the keyboard goes on from the page it led to.
    requestAnimationFrame(() => document.getElementById('settings-page')?.focus({ preventScroll: true }));
  };
  return (
    <div data-testid="all-projects-note" className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-4 text-sm text-text-secondary">
      <p className="m-0">{t(rest ? 'scope.restGlobal' : 'scope.allGlobal')}</p>
      {showGlobal && <Button variant="line" onClick={edit}>{t('scope.editInGlobal')}</Button>}
    </div>
  );
}
