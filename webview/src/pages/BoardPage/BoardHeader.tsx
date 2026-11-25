import { CodeBracketSquareIcon, ViewColumnsIcon } from '@heroicons/react/24/outline';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { useTranslation } from '@/i18n';

export type BoardTab = 'issues' | 'pullRequests';
const TABS: BoardTab[] = ['issues', 'pullRequests'];
const TAB_ICON = { issues: ViewColumnsIcon, pullRequests: CodeBracketSquareIcon } as const;

/**
 * The board's header row, the shell's PageHeader holding the tab row (Issues, Pull requests). The
 * board's name is read out but not drawn: the tabs say where you are.
 */
export function BoardHeader({ tab, onTab }: { tab: BoardTab; onTab: (tab: BoardTab) => void }) {
  const { t } = useTranslation('board');

  return (
    <PageHeader title={t('title')} titleHidden>
      <div role="tablist" aria-label={t('title')} data-board-tabs className="board-switch flex shrink-0 items-center">
        {TABS.map(each => {
          const Glyph = TAB_ICON[each];
          return (
            <button
              key={each}
              type="button"
              role="tab"
              aria-selected={tab === each}
              data-board-tab={each}
              onClick={() => onTab(each)}
              className={`flex h-[26px] items-center justify-center gap-1.5 whitespace-nowrap rounded-[7px] px-3.5 text-body font-medium focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus ${tab === each ? 'text-text-primary' : 'text-text-secondary hover:text-text-primary'}`}
            >
              <Glyph width={15} height={15} aria-hidden="true" />
              {t(`tabs.${each}`)}
            </button>
          );
        })}
      </div>
    </PageHeader>
  );
}
