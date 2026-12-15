import { describe, expect, it } from 'vitest';
import type { NativeTeamTemplate } from '@/shared';
import { reviewingAgents } from '../useReviewTeams';

const template = (patch: Partial<NativeTeamTemplate>): NativeTeamTemplate => ({
  id: 't-1', name: 'Backend', description: '', agents: [], createdAt: null, updatedAt: null, ...patch,
});

describe('the agents of a team that review a pull request', () => {
  it('are its list, then the agents its steps name, each once, keeping only the ones that are on', () => {
    const team = template({
      agents: ['code-reviewer', 'gone-agent', 'debugger'],
      plan: { goal: '', steps: [
        { title: 'Check', prompt: '', agent: 'debugger' },
        { title: 'Test', prompt: '', agent: 'test-writer' },
        { title: 'Anyone', prompt: '' },
      ] } as NativeTeamTemplate['plan'],
    });
    expect(reviewingAgents(team, new Set(['code-reviewer', 'debugger', 'test-writer']))).toEqual(['code-reviewer', 'debugger', 'test-writer']);
  });

  it('are none when no agent of it is on, so the team cannot be picked', () => {
    expect(reviewingAgents(template({ agents: ['gone-agent'] }), new Set(['code-reviewer']))).toEqual([]);
  });
});
