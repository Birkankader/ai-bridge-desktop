import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SheetContext, SheetHeader, SheetSubBar, groupOfIndex, type SheetNav, type SheetPillGroup } from '../SheetParts';
import { buildProjects } from '@/workspaces/projectTags';
import { groupFilesByProject } from '@/workspaces/groupByProject';

vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:\\Projects\\ai-bridge' }) }));
const chat = vi.hoisted(() => ({ workspace: null as null | { projects: ReturnType<typeof buildProjects> } }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => chat.workspace }));
afterEach(() => {
  cleanup();
  chat.workspace = null;
});

const AI = 'D:\\Projects\\ai-bridge';
const SITE = 'D:\\Projects\\personel-website';
const [main, site] = buildProjects([AI, SITE]);

const files = [
  { path: `${SITE}\\src\\data\\projects.ts`, added: 3, removed: 3 },
  { path: `${AI}\\README.md`, added: 2, removed: 0 },
];

/** The nav the session review builds for [files], the way ReviewSheetFrame does it. */
function navFor(index: number, git: Record<string, { branch: string | null; changedFiles: number }> = {}): SheetNav {
  const projects = [main, site];
  const groups = groupFilesByProject(files, projects);
  const ordered = groups.flatMap((g) => g.files);
  let from = 0;
  const pillGroups: SheetPillGroup[] = groups.map((g) => {
    const entry = { key: g.project?.path ?? '', project: g.project, from, count: g.files.length, git: g.project ? git[g.project.path] : undefined };
    from += g.files.length;
    return entry;
  });
  return {
    pills: ordered.map((file) => ({
      key: file.path, label: file.path.split('\\').pop() ?? file.path, title: file.path, added: file.added, removed: file.removed,
    })),
    index,
    onSelect: vi.fn(),
    groups: pillGroups,
  };
}

const sheet = { titleId: 'sheet-title', registerEscape: () => () => {}, close: vi.fn(), expanded: false, toggleExpanded: vi.fn() };
const inSheet = (node: React.ReactNode) => <SheetContext.Provider value={sheet}>{node}</SheetContext.Provider>;

describe('the review sheet\'s file bar, grouped by project (board 2E)', () => {
  it('orders the pills by project, the main project first', () => {
    const nav = navFor(0);
    expect(nav.pills.map((p) => p.label)).toEqual(['README.md', 'projects.ts']);
    expect(nav.groups?.map((g) => [g.project?.name, g.from, g.count])).toEqual([['ai-bridge', 0, 1], ['personel-website', 1, 1]]);
  });

  it('heads each project\'s pills with its tag, branch and how many changes are not committed', () => {
    render(inSheet(
      <SheetSubBar
        nav={navFor(0, {
          [AI]: { branch: 'Ai-Bridge-UI-Refactor', changedFiles: 1 },
          [SITE]: { branch: 'main', changedFiles: 4 },
        })}
      />,
    ));
    const groups = screen.getAllByTestId('review-project-group');
    expect(groups).toHaveLength(2);
    expect(within(groups[0]).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(groups[0]).getByText('Ai-Bridge-UI-Refactor')).toBeInTheDocument();
    expect(within(groups[0]).getByText('1 change, not committed')).toBeInTheDocument();
    expect(within(groups[0]).getByRole('button', { name: /README\.md/ })).toBeInTheDocument();
    expect(within(groups[1]).getByText('personel-website')).toBeInTheDocument();
    expect(within(groups[1]).getByText('main')).toBeInTheDocument();
    expect(within(groups[1]).getByText('4 changes, not committed')).toBeInTheDocument();
    expect(within(groups[1]).getByRole('button', { name: /projects\.ts/ })).toBeInTheDocument();
  });

  it('shows nothing extra for a project whose git state is not known', () => {
    render(inSheet(<SheetSubBar nav={navFor(0, { [AI]: { branch: 'main', changedFiles: 0 } })} />));
    const groups = screen.getAllByTestId('review-project-group');
    expect(within(groups[0]).getByText('Nothing uncommitted')).toBeInTheDocument();
    expect(within(groups[1]).getByText('personel-website')).toBeInTheDocument();
    expect(within(groups[1]).queryByText(/not committed|Nothing uncommitted/)).not.toBeInTheDocument();
  });

  it('selecting a pill selects its position in the whole list', () => {
    const nav = navFor(0);
    render(inSheet(<SheetSubBar nav={nav} />));
    fireEvent.click(screen.getByRole('button', { name: /projects\.ts/ }));
    expect(nav.onSelect).toHaveBeenCalledWith(1);
  });

  it('marks the current file with aria-current', () => {
    render(inSheet(<SheetSubBar nav={navFor(1)} />));
    expect(screen.getByRole('button', { name: /projects\.ts/ })).toHaveAttribute('aria-current', 'true');
    expect(screen.getByRole('button', { name: /README\.md/ })).not.toHaveAttribute('aria-current');
  });

  it('is the flat bar it was when there are no groups', () => {
    const nav = navFor(0);
    render(inSheet(<SheetSubBar nav={{ ...nav, groups: undefined }} />));
    expect(screen.queryByTestId('review-project-group')).not.toBeInTheDocument();
    expect(screen.getAllByRole('button')).toHaveLength(2);
  });

  it('puts the file\'s project tag in the header, and writes its folder relative to that project', () => {
    render(inSheet(<SheetHeader kicker="Changes in this session" filePath={`${SITE}\\src\\data\\projects.ts`} added={3} removed={3} nav={navFor(1)} />));
    const header = screen.getByRole('banner');
    expect(within(header).getByText('personel-website').closest('[data-project-tag]')).toBeInTheDocument();
    expect(within(header).getByText('projects.ts')).toBeInTheDocument();
    expect(within(header).getByText('src/data/')).toBeInTheDocument();
  });

  it('names the file\'s project in a pending edit\'s header too, where the sheet has no groups', () => {
    chat.workspace = { projects: buildProjects([AI, SITE]) };
    render(inSheet(<SheetHeader kicker="Edit" filePath={`${SITE}\\src\\data\\projects.ts`} added={3} removed={3} />));
    const header = screen.getByRole('banner');
    expect(within(header).getByText('personel-website').closest('[data-project-tag]')).toBeInTheDocument();
    expect(within(header).getByText('src/data/')).toBeInTheDocument();
  });

  it('draws no tag in the header outside a workspace', () => {
    render(inSheet(<SheetHeader kicker="Edit" filePath={`${AI}\\README.md`} added={1} removed={0} />));
    expect(within(screen.getByRole('banner')).queryByText('ai-bridge')).not.toBeInTheDocument();
  });

  it('groupOfIndex finds the group a file belongs to', () => {
    const nav = navFor(0);
    expect(groupOfIndex(nav, 0)?.project?.name).toBe('ai-bridge');
    expect(groupOfIndex(nav, 1)?.project?.name).toBe('personel-website');
    expect(groupOfIndex(nav, 2)).toBeUndefined();
    expect(groupOfIndex(undefined, 0)).toBeUndefined();
  });
});
