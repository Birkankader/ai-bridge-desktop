import { describe, expect, it } from 'vitest';
import { Route, SETTINGS_SUB_ROUTES, settingsGroupForRoute } from '../routes';
describe('office settings navigation', () => {
  it('has three main destinations', () => {
    expect(SETTINGS_SUB_ROUTES).toEqual([Route.SETTINGS_GENERAL, Route.SETTINGS_APPEARANCE, Route.SETTINGS_CLI]);
  });
  it.each([Route.SETTINGS_MODEL, Route.SETTINGS_PERMISSIONS, Route.SETTINGS_IDE])('retains %s in chat settings', route => {
    expect(settingsGroupForRoute(route)).toBe(Route.SETTINGS_GENERAL);
  });
  it.each([Route.SETTINGS_ACCOUNT, Route.SETTINGS_USAGE, Route.SETTINGS_TUNNEL, Route.SETTINGS_ABOUT, Route.SETTINGS_PRIVACY])('maps %s to connection settings', route => {
    expect(settingsGroupForRoute(route)).toBe(Route.SETTINGS_CLI);
  });
});
