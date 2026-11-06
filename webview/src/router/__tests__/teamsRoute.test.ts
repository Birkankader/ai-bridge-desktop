import { describe, expect, it } from 'vitest';
import { Route, isTeamsRoute, parseTeamIdFromPath, pathToRoute, routeToPath, teamToPath } from '../routes';

describe('the Teams routes', () => {
  it('resolves the page and one team, and leaves the other routes alone', () => {
    expect(pathToRoute('/teams')).toBe(Route.TEAMS);
    expect(pathToRoute('/teams/t-1')).toBe(Route.TEAM);
    expect(pathToRoute('/teams/')).not.toBe(Route.TEAM);
    expect(pathToRoute('/sessions/abc')).toBe(Route.SESSION);
    expect(pathToRoute('/settings/model')).toBe(Route.SETTINGS_MODEL);
    expect(routeToPath(Route.TEAMS)).toBe('/teams');
    expect(isTeamsRoute(Route.TEAMS)).toBe(true);
    expect(isTeamsRoute(Route.TEAM)).toBe(true);
    expect(isTeamsRoute(Route.SESSION)).toBe(false);
  });

  it('round-trips a team id, escaped', () => {
    expect(teamToPath('abc')).toBe('/teams/abc');
    expect(parseTeamIdFromPath(teamToPath('a b/c'))).toBe('a b/c');
    expect(parseTeamIdFromPath('/teams')).toBeNull();
    expect(parseTeamIdFromPath('/teams/')).toBeNull();
    expect(parseTeamIdFromPath('/sessions/x')).toBeNull();
  });
});
