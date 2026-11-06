import { describe, expect, it } from 'vitest';
import {
  Route,
  agentToPath,
  isTeamsRoute,
  parseAgentNameFromPath,
  parseSkillNameFromPath,
  parseTeamIdFromPath,
  pathToRoute,
  routeToPath,
  skillToPath,
  teamToPath,
  teamsAreaTab,
} from '../routes';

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

describe('the Agents and Skills tabs of the same area', () => {
  it('resolves both lists and one agent or skill, and tells which tab a route is on', () => {
    expect(pathToRoute('/agents')).toBe(Route.AGENTS);
    expect(pathToRoute('/agents/postgis')).toBe(Route.AGENT);
    expect(pathToRoute('/agents/')).not.toBe(Route.AGENT);
    expect(pathToRoute('/skills')).toBe(Route.SKILLS);
    expect(pathToRoute('/skills/release')).toBe(Route.SKILL);
    expect(routeToPath(Route.AGENTS)).toBe('/agents');
    expect(routeToPath(Route.SKILLS)).toBe('/skills');
    expect(teamsAreaTab(Route.TEAM)).toBe('teams');
    expect(teamsAreaTab(Route.AGENT)).toBe('agents');
    expect(teamsAreaTab(Route.SKILLS)).toBe('skills');
    expect(teamsAreaTab(Route.SETTINGS_MODEL)).toBeNull();
    // The whole area is global, as the Teams page is.
    for (const route of [Route.AGENTS, Route.AGENT, Route.SKILLS, Route.SKILL]) expect(isTeamsRoute(route)).toBe(true);
  });

  it('round-trips a name, escaped, and reads nothing from another path', () => {
    expect(agentToPath('postgis')).toBe('/agents/postgis');
    expect(parseAgentNameFromPath(agentToPath('a b'))).toBe('a b');
    expect(parseAgentNameFromPath('/agents')).toBeNull();
    expect(parseAgentNameFromPath('/skills/x')).toBeNull();
    expect(skillToPath('release')).toBe('/skills/release');
    expect(parseSkillNameFromPath(skillToPath('a%b'))).toBe('a%b');
    expect(parseSkillNameFromPath('/skills/')).toBeNull();
  });
});
