import { describe, it, expect, vi } from 'vitest';
import { getSettingsItems } from '../items';
import { Route } from '@/router';
const open = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: open }));
describe('office settings commands', () => {
  it('omits account login and switching', () => {
    expect(getSettingsItems().map(item => item.id)).toEqual(['general-config']);
  });
  it('opens chat settings', async () => {
    await getSettingsItems()[0].execute();
    expect(open).toHaveBeenCalledWith(Route.SETTINGS_GENERAL);
  });
});
