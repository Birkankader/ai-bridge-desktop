import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { IDENTITY_COLORS, IDENTITY_ICONS, MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  isConnected: true,
  request: vi.fn(),
  pushes: new Map<string, () => void>(),
  subscribe: vi.fn(),
  onConnectionChange: vi.fn(() => () => {}),
}));
vi.mock('@/api/bridge/Bridge', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/Bridge')>()),
  getBridge: () => bridge,
}));

import {
  AgentMark,
  AppearancePicker,
  IdentityMark,
  TEAM_DEFAULT_ICONS,
  TeamMark,
  agentLook,
  defaultAgentLook,
  defaultTeamLook,
  resetIdentityStores,
  stableHash,
  teamLook,
  type Appearance,
} from '..';

let agents: Array<{ name: string; color?: string; icon?: string }> = [];

beforeEach(() => {
  resetIdentityStores();
  agents = [];
  bridge.isConnected = true;
  bridge.pushes.clear();
  bridge.request.mockReset();
  bridge.request.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_AGENTS) return { folder: '', notice: null, agents };
    if (type === MessageType.GET_NATIVE_TEAM_TEMPLATES) return { templates: [{ id: 't1', name: 'Index', color: 'green', icon: 'rocket' }] };
    throw new Error(`unexpected ${type}`);
  });
  bridge.subscribe.mockReset();
  bridge.subscribe.mockImplementation((type: string, handler: () => void) => {
    bridge.pushes.set(type, handler);
    return () => bridge.pushes.delete(type);
  });
});

afterEach(() => {
  cleanup();
  resetIdentityStores();
});

describe('the default look', () => {
  it('is the same for the same name every time, from a fixed hash and not from a random or a session', () => {
    // FNV-1a of the empty string and of "a": fixed numbers, so a default cannot move between releases unnoticed.
    expect(stableHash('')).toBe(0x811c9dc5);
    expect(stableHash('a')).toBe(0xe40c292c);
    expect(defaultAgentLook('postgis')).toEqual(defaultAgentLook('postgis'));
    expect(agentLook('postgis')).toEqual(agentLook('postgis'));
    expect(defaultTeamLook('t1')).toEqual(defaultTeamLook('t1'));
  });

  it('spreads names over the colours, and keeps the group icons for teams', () => {
    const names = Array.from({ length: 64 }, (_, index) => `agent-${index}`);
    expect(new Set(names.map(name => defaultAgentLook(name).color)).size).toBeGreaterThan(4);
    for (const name of names) {
      expect(IDENTITY_COLORS).toContain(defaultAgentLook(name).color);
      expect(IDENTITY_ICONS).toContain(defaultAgentLook(name).icon);
      expect(TEAM_DEFAULT_ICONS).not.toContain(defaultAgentLook(name).icon);
      expect(TEAM_DEFAULT_ICONS).toContain(defaultTeamLook(name).icon);
    }
  });

  it('takes what the file names part by part, and ignores a value the app does not know', () => {
    const fallback = defaultAgentLook('postgis');
    expect(agentLook('postgis', 'blue', 'map')).toEqual({ kind: 'agent', color: 'blue', icon: 'map' });
    expect(agentLook('postgis', 'blue', null)).toEqual({ kind: 'agent', color: 'blue', icon: fallback.icon });
    expect(agentLook('postgis', 'chartreuse', 'dragon')).toEqual({ kind: 'agent', ...fallback });
    // No name is the general agent, never a colour of its own.
    expect(agentLook(null)).toEqual({ kind: 'general' });
    // A team's default comes from its id, so renaming it keeps the look.
    expect(teamLook('t1')).toEqual({ kind: 'team', ...defaultTeamLook('t1') });
  });
});

describe('the mark', () => {
  it('is decoration beside a name, and an image with the name when drawn alone', () => {
    const { container } = render(<>
      <IdentityMark look={agentLook('postgis', 'blue', 'map')} />
      <IdentityMark look={agentLook('postgis', 'blue', 'map')} label="postgis" />
    </>);
    const [decoration] = Array.from(container.querySelectorAll('[data-identity-mark]'));
    expect(decoration).toHaveAttribute('aria-hidden', 'true');
    expect(decoration).toHaveAttribute('data-identity-color', 'blue');
    expect(decoration).toHaveAttribute('data-identity-icon', 'map');
    expect(screen.getByRole('img', { name: 'postgis' })).toBeInTheDocument();
  });

  it('draws a team round and an agent square, and the general agent in its own neutral mark', () => {
    const { container } = render(<>
      <IdentityMark look={teamLook('t1', 'blue', 'map')} />
      <IdentityMark look={agentLook('a', 'blue', 'map')} />
      <IdentityMark look={agentLook(null)} />
    </>);
    const [team, agent, general] = Array.from(container.querySelectorAll<HTMLElement>('[data-identity-mark]'));
    expect(team.className).toContain('rounded-full');
    expect(agent.className).not.toContain('rounded-full');
    expect(general).toHaveAttribute('data-identity-mark', 'general');
    expect(general).not.toHaveAttribute('data-identity-color');
    expect(general.className).toContain('--identity-general-bg');
  });

  it("reads the window's agent list once for many marks, and again when the core says it changed", async () => {
    agents = [{ name: 'postgis', color: 'pink', icon: 'database' }];
    const { container } = render(<>
      <AgentMark name="postgis" />
      <AgentMark name="postgis" />
      <AgentMark name="other" />
    </>);
    await waitFor(() => expect(container.querySelector('[data-identity-color="pink"]')).not.toBeNull());
    expect(bridge.request).toHaveBeenCalledTimes(1);
    const marks = container.querySelectorAll('[data-identity-mark]');
    expect(marks[0]).toHaveAttribute('data-identity-icon', 'database');
    expect(marks[1]).toHaveAttribute('data-identity-icon', 'database');
    // The one the list does not name keeps its default.
    expect(marks[2]).toHaveAttribute('data-identity-color', defaultAgentLook('other').color);
    expect(marks[2]).toHaveAttribute('data-identity-icon', defaultAgentLook('other').icon);

    agents = [{ name: 'postgis', color: 'green', icon: 'database' }];
    await act(async () => { bridge.pushes.get(MessageType.NATIVE_AGENTS_UPDATED)?.(); });
    await waitFor(() => expect(container.querySelectorAll('[data-identity-color="green"]')).toHaveLength(2));
    expect(bridge.request).toHaveBeenCalledTimes(2);
  });

  it('asks for nothing when the caller hands it the look, or while the window has no connection', async () => {
    bridge.isConnected = false;
    const { container } = render(<><AgentMark name="postgis" /><TeamMark id="t1" color="blue" icon={null} /></>);
    await act(async () => {});
    expect(bridge.request).not.toHaveBeenCalled();
    expect(container.querySelectorAll('[data-identity-mark]')[1]).toHaveAttribute('data-identity-color', 'blue');
  });

  it("reads a team's own look from the window's team list", async () => {
    const { container } = render(<TeamMark id="t1" />);
    await waitFor(() => expect(container.querySelector('[data-identity-mark="team"]')).toHaveAttribute('data-identity-color', 'green'));
    expect(container.querySelector('[data-identity-mark="team"]')).toHaveAttribute('data-identity-icon', 'rocket');
  });
});

describe('the appearance row', () => {
  function Picker({ initial, onChange }: { initial: Appearance; onChange: (next: Appearance) => void }) {
    return <AppearancePicker kind="agent" defaultKey="postgis" value={initial} onChange={onChange} />;
  }

  it('offers Default, the colours and the icons as radios with names, and says what Default is', () => {
    const onChange = vi.fn();
    render(<Picker initial={{ color: null, icon: null }} onChange={onChange} />);
    const fallback = defaultAgentLook('postgis');
    const colorName = { red: 'Red', orange: 'Orange', yellow: 'Yellow', green: 'Green', cyan: 'Cyan', blue: 'Blue', purple: 'Purple', pink: 'Pink' }[fallback.color];
    expect(screen.getByRole('radio', { name: `Default color (${colorName})` })).toBeChecked();
    expect(screen.getAllByRole('radio')).toHaveLength(1 + IDENTITY_COLORS.length + 1 + IDENTITY_ICONS.length);
    fireEvent.click(screen.getByRole('radio', { name: 'Purple' }));
    expect(onChange).toHaveBeenLastCalledWith({ color: 'purple', icon: null });
    fireEvent.click(screen.getByRole('radio', { name: 'Rocket' }));
    expect(onChange).toHaveBeenLastCalledWith({ color: null, icon: 'rocket' });
  });

  it('goes back to the default with Default, and shows the result beside the row', () => {
    const onChange = vi.fn();
    const { container } = render(<Picker initial={{ color: 'purple', icon: 'rocket' }} onChange={onChange} />);
    expect(container.querySelector('[data-identity-mark]')).toHaveAttribute('data-identity-color', 'purple');
    expect(screen.getByRole('radio', { name: 'Purple' })).toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: /^Default color/ }));
    expect(onChange).toHaveBeenLastCalledWith({ color: null, icon: 'rocket' });
  });
});
