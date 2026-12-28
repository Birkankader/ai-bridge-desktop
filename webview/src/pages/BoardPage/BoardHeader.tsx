import { CodeBracketSquareIcon, MegaphoneIcon, ViewColumnsIcon } from '@heroicons/react/24/outline';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { useTranslation } from '@/i18n';
import { Tabs } from '@/components/Tabs';
import { useLedgerView } from '@/hooks/useLedgerView';

export type BoardTab = 'issues' | 'pullRequests' | 'changelog';
export const BOARD_TABS: readonly BoardTab[] = ['issues', 'pullRequests', 'changelog'];
const TAB_ICON = { issues: ViewColumnsIcon, pullRequests: CodeBracketSquareIcon, changelog: MegaphoneIcon } as const;

/**
 * The board's header row, the shell's PageHeader holding the tab row (Issues, Pull requests,
 * Changelog). The
 * board's name is read out but not drawn: the tabs say where you are.
 */
export function BoardHeader({ tab, onTab }: { tab: BoardTab; onTab: (tab: BoardTab) => void }) {
  const { t } = useTranslation('board');
  const ledger = useLedgerView();

  return (
    <PageHeader back title={t('title')} titleHidden>
      <Tabs
        look="segmented"
        fill={!ledger}
        label={t('title')}
        className="shrink-0"
        value={tab}
        onSelect={onTab}
        items={BOARD_TABS.map(each => {
          const Glyph = TAB_ICON[each];
          return {
            id: each,
            icon: <Glyph width={15} height={15} aria-hidden="true" />,
            label: t(`tabs.${each}`),
            data: { 'data-board-tab': each },
          };
        })}
      />
    </PageHeader>
  );
}
