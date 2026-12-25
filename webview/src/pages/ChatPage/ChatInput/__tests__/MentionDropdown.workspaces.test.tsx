import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MentionDropdown } from '../MentionDropdown';
import { MentionItemType, MentionResult, type MentionLinkState } from '../hooks/useMention';
import { mentionGroupsOf } from '@/workspaces/mentionGroups';
import { buildProjects } from '@/workspaces/projectTags';

Element.prototype.scrollIntoView = vi.fn();
afterEach(cleanup);

const [main, site] = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Projects\\personel-website']);
const file = (relativePath: string) => new MentionResult({ relativePath, type: MentionItemType.File });

const results = [
  file('backend/projects-store.ts').withProject(main),
  file('backend/getProjects.ts').withProject(main),
  file('src/data/projects.ts').withProject(site, true),
];

function link(over: Partial<MentionLinkState> = {}): MentionLinkState {
  return {
    project: site, saveAsWorkspace: true, setSaveAsWorkspace: vi.fn(), busy: false, error: null,
    workspaceNames: ['ai-bridge', 'personel-website'], ...over,
  };
}

function renderMenu(over: { onHighlight?: (index: number) => void; selectedIndex?: number; link?: MentionLinkState | null; list?: MentionResult[] } = {}) {
  const list = over.list ?? results;
  const onSelect = vi.fn();
  render(
    <MentionDropdown
      results={list}
      selectedIndex={over.selectedIndex ?? 0}
      isLoading={false}
      onSelect={onSelect}
      onHighlight={over.onHighlight}
      onClose={vi.fn()}
      groups={mentionGroupsOf(list)}
      link={over.link === undefined ? link() : over.link}
    />,
  );
  return { onSelect };
}

describe('MentionDropdown: groups by project (board 2F)', () => {
  it('draws a header for each project: its tag, whether it is in the chat, and how many matches', () => {
    renderMenu();
    const headers = document.querySelectorAll('li[role="presentation"]');
    expect(headers).toHaveLength(2);
    expect(within(headers[0] as HTMLElement).getByText('ai-bridge')).toBeInTheDocument();
    expect(within(headers[0] as HTMLElement).getByText('in this chat')).toBeInTheDocument();
    expect(within(headers[0] as HTMLElement).getByText('2')).toBeInTheDocument();
    expect(within(headers[1] as HTMLElement).getByText('personel-website')).toBeInTheDocument();
    expect(within(headers[1] as HTMLElement).getByText('not linked to this chat')).toBeInTheDocument();
  });

  it('shows "Link and add" on the highlighted row of an unlinked project, and only there', () => {
    renderMenu({ selectedIndex: 2 });
    expect(screen.getByText('Link and add')).toBeInTheDocument();
    cleanup();
    renderMenu({ selectedIndex: 0 });
    expect(screen.queryByText('Link and add')).not.toBeInTheDocument();
  });

  it('says it is linking while the link is made', () => {
    renderMenu({ selectedIndex: 2, link: link({ busy: true }) });
    expect(screen.getByText('Linking…')).toBeInTheDocument();
  });

  it('previews another project before linking it with the mouse', () => {
    const onHighlight = vi.fn();
    const { onSelect } = renderMenu({ onHighlight, link: null });
    fireEvent.mouseDown(screen.getByRole('button', { name: /src\/data\/projects\.ts/ }));
    expect(onHighlight).toHaveBeenCalledWith(2);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('chooses a row on mouse down, which keeps the composer\'s focus', () => {
    const { onSelect } = renderMenu();
    fireEvent.mouseDown(screen.getByRole('button', { name: /src\/data\/projects\.ts/ }));
    expect(onSelect).toHaveBeenCalledWith(2);
  });

  it('is a plain list when the results carry no projects', () => {
    const plain = [file('src/App.tsx')];
    renderMenu({ list: plain, link: null });
    expect(document.querySelectorAll('li[role="presentation"]')).toHaveLength(0);
    expect(screen.getByText('src/App.tsx')).toBeInTheDocument();
  });
});

describe('MentionDropdown: the linking footer', () => {
  it('explains in one sentence what linking does, and what the command line would say', () => {
    renderMenu();
    expect(screen.getByText(/If you link personel-website, it is added to this chat/)).toBeInTheDocument();
    expect(screen.getByText(/On the command line:/)).toHaveTextContent("--add-dir 'D:\\Projects\\personel-website'");
  });

  // The hint is a line to paste: it is quoted for the shell the way the workspace dialog's line is.
  it('quotes the path in the command line hint, so a path with a space can be pasted', () => {
    const [, spaced] = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\Documents\\My Projects\\personel website']);
    renderMenu({ link: link({ project: spaced }) });
    expect(screen.getByText(/On the command line:/)).toHaveTextContent("--add-dir 'D:\\Documents\\My Projects\\personel website'");
  });

  it('writes a POSIX path for sh, with a quote inside it closed, escaped and reopened', () => {
    const [, posix] = buildProjects(['/home/me/ai-bridge', "/srv/it's here"]);
    renderMenu({ link: link({ project: posix }) });
    expect(screen.getByText(/On the command line:/)).toHaveTextContent("--add-dir '/srv/it'\\''s here'");
  });

  it('keeps $ and brackets literal in a PowerShell path', () => {
    const [, odd] = buildProjects(['D:\\Projects\\ai-bridge', 'D:\\cost$HOME\\app [v2]']);
    renderMenu({ link: link({ project: odd }) });
    expect(screen.getByText(/On the command line:/)).toHaveTextContent("--add-dir 'D:\\cost$HOME\\app [v2]'");
  });

  it('offers "Save as an environment" as a checkbox that follows the state, naming the projects it would hold', () => {
    const setSaveAsWorkspace = vi.fn();
    renderMenu({ link: link({ setSaveAsWorkspace }) });
    const box = screen.getByRole('checkbox', { name: /Save as an environment/ });
    expect(box).toBeChecked();
    expect(screen.getByText('ai-bridge and personel-website')).toBeInTheDocument();
    fireEvent.click(box);
    expect(setSaveAsWorkspace).toHaveBeenCalledWith(false);
  });

  it('shows why a link failed', () => {
    renderMenu({ link: link({ error: 'Not a folder' }) });
    expect(screen.getByRole('alert')).toHaveTextContent("Couldn't link the project: Not a folder");
  });

  it('is absent when no unlinked project is listed', () => {
    renderMenu({ link: null });
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(document.querySelector('[data-mention-link]')).toBeNull();
  });
});

describe('MentionDropdown: the note for a chat that cannot use linked projects', () => {
  const renderWithNote = (note?: string) => {
    const list = [file('src/App.tsx')];
    render(
      <MentionDropdown results={list} selectedIndex={0} isLoading={false} onSelect={vi.fn()} onClose={vi.fn()} link={null} note={note} />,
    );
  };

  it('says it at the foot of the menu when given', () => {
    renderWithNote('Linked projects are used only with Claude Code.');
    expect(document.querySelector('[data-mention-note]')).toHaveTextContent('Linked projects are used only with Claude Code.');
  });

  it('draws nothing without one', () => {
    renderWithNote(undefined);
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });
});
