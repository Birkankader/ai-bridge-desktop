import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Route } from '@/router/routes';
import { OfficeNoticeHost } from '../OfficeNotice';
import { OfficePage } from '../OfficePage';
import type { OfficeView } from '../officeTypes';

const { bridge, office, openSettingsAt } = vi.hoisted(() => ({
  bridge: { isConnected: false, send: vi.fn(), subscribe: vi.fn(() => () => undefined) },
  office: { view: null as OfficeView | null, update: vi.fn() },
  openSettingsAt: vi.fn(),
}));
vi.mock('../useOffice', () => ({ useOffice: () => office }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: {} }), useSettingsOrNull: () => null }));
vi.mock('@/hooks/useTheme', () => ({ useTheme: () => ({ isDark: false }) }));
vi.mock('@/components/AppShell/PageHeader', () => ({ PageHeader: () => null }));
// Three.js needs a graphics card.
vi.mock('../OfficeRoom', () => ({ OfficeRoom: () => null, OfficeCover: () => null }));

const connected: OfficeView = {
  enabled: true, url: 'http://office.example.com:7420', customUrl: null, builtInUrl: '', informed: true, notice: null,
  me: { id: 'ada', name: 'Ada', state: 'idle' }, status: { phase: 'connected', error: null, at: 1 },
  people: [{ id: 'ada', name: 'Ada', state: 'idle', you: true }], leaderboard: null,
  serverNow: 1, every: 15, today: { date: '2026-01-02', input: 0, output: 0 },
};

beforeEach(() => {
  openSettingsAt.mockReset();
  office.update.mockReset().mockResolvedValue(undefined);
});

afterEach(() => vi.useRealTimers());

describe("the ways to the office's settings", () => {
  it('has one under the status of a connected office', async () => {
    office.view = connected;
    await act(async () => { render(<OfficePage />); });
    fireEvent.click(screen.getByRole('button', { name: 'Office settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_INTEGRATIONS, { settingId: 'office' });
  });

  it('opens the switch, not the address, from the notice that says what the office sends', () => {
    vi.useFakeTimers();
    office.view = { ...connected, informed: false };
    render(<OfficeNoticeHost />);
    act(() => { vi.advanceTimersByTime(2000); });
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(office.update).toHaveBeenCalledWith({ informed: true });
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_INTEGRATIONS, { settingId: 'office' });
  });
});
