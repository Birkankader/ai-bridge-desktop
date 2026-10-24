import { afterEach, describe, expect, it } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import type { ContextUsage } from '@/utils/parseContextUsage';
import { ContextDetailSections } from '../ContextDetailSections';
import { ContextUsageGrid } from '../ContextUsageGrid';
import type { GridAllocation } from '../gridAllocation';

const ALLOCATION: GridAllocation = {
  segments: [
    { name: 'Messages', tokens: 10, tokensLabel: '10', percent: 50, free: false, colorClass: 'text-red-500', cells: 1 },
  ],
  freeCells: 2,
  totalCells: 3,
};

const DATA: ContextUsage = {
  model: 'claude-test',
  tokensUsedLabel: '1k',
  tokensTotalLabel: '200k',
  percentUsed: 1,
  categories: [],
  customAgents: [{ name: 'reviewer', source: 'Project', tokensLabel: '40' }],
  memoryFiles: [{ type: 'Project', path: '/repo/CLAUDE.md', tokensLabel: '300' }],
  skills: [{ name: 'deploy', source: 'Project', tokensLabel: '25' }],
  mcpTools: [{ tool: 'mcp__a__read', server: 'a', tokensLabel: '12' }],
};

describe('context usage card text follows the interface language', () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it('grid: accessible name and free-space tooltips', () => {
    const { container } = render(<ContextUsageGrid allocation={ALLOCATION} />);

    expect(screen.getByRole('img', { name: 'Context window usage grid' })).toBeInTheDocument();
    expect([...container.querySelectorAll('span[title]')].map((el) => el.getAttribute('title'))).toEqual([
      'Messages · 10',
      'Free space',
      'Free space',
    ]);
  });

  it('grid: translated in Turkish', async () => {
    await act(() => i18n.changeLanguage('tr'));
    const { container } = render(<ContextUsageGrid allocation={ALLOCATION} />);

    expect(screen.getByRole('img', { name: 'Bağlam penceresi kullanım ızgarası' })).toBeInTheDocument();
    expect(container.querySelector('span[title="Boş alan"]')).not.toBeNull();
    expect(container.querySelector('span[title="Free space"]')).toBeNull();
  });

  it('detail sections: English headings, with paths and commands literal', () => {
    render(<ContextDetailSections data={DATA} />);

    expect(screen.getByRole('heading', { name: 'MCP Tools' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Custom Agents' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Memory Files' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Skills' })).toBeInTheDocument();
    expect(screen.getByText('· /mcp (loaded on-demand)')).toBeInTheDocument();
    expect(screen.getByText('· .claude/agents/')).toBeInTheDocument();
    expect(screen.getByText('· /memory')).toBeInTheDocument();
    expect(screen.getByText('· /skills')).toBeInTheDocument();
  });

  it('detail sections: headings and MCP caption translated in Turkish, literal captions unchanged', async () => {
    await act(() => i18n.changeLanguage('tr'));
    render(<ContextDetailSections data={DATA} />);

    expect(screen.getByRole('heading', { name: 'MCP araçları' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Özel ajanlar' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Bellek dosyaları' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Yetenekler' })).toBeInTheDocument();
    expect(screen.getByText('· /mcp (isteğe bağlı yüklenir)')).toBeInTheDocument();
    expect(screen.getByText('· .claude/agents/')).toBeInTheDocument();
  });
});
