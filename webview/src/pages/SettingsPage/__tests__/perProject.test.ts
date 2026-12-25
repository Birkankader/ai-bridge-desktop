import { describe, expect, it } from 'vitest';
import { SETTINGS_ENTRIES } from '../catalog';
import { isPerProject } from '../perProject';

const external = SETTINGS_ENTRIES.filter((entry) => entry.externalPerProject);

describe('isPerProject', () => {
  it('leaves out what the built-in agent does not read from a project, unless the project holds it already', () => {
    expect(external.map((entry) => entry.id).sort()).toEqual(['computer-use', 'response-language', 'web-tools']);
    for (const entry of external) {
      expect(isPerProject(entry, 'claude'), entry.id).toBe(true);
      expect(isPerProject(entry, 'native'), entry.id).toBe(false);
      expect(isPerProject(entry, undefined), entry.id).toBe(false);
      // By its key: without one in the catalog, a value left behind could never be given back.
      expect(isPerProject(entry, 'native', [entry.settingKey ?? '']), entry.id).toBe(true);
      expect(isPerProject(entry, 'native', ['theme']), entry.id).toBe(false);
    }
  });

  it('never shows a setting for all projects only, whatever a project\'s file names', () => {
    const global = SETTINGS_ENTRIES.filter((entry) => !entry.scoped && entry.settingKey);
    expect(global.length).toBeGreaterThan(0);
    for (const entry of global) expect(isPerProject(entry, 'claude', [entry.settingKey!]), entry.id).toBe(false);
  });
});
