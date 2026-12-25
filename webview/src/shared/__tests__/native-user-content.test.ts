import { describe, expect, it } from 'vitest';
import { IDENTITY_COLORS, IDENTITY_ICONS, isIdentityColor, isIdentityIcon } from '../identity';
import { parseFieldError } from '../native-user-content';

describe('parseFieldError', () => {
  it('reads the field and strips the prefix', () => {
    expect(parseFieldError('[field description] It can be at most 1024 characters.')).toEqual({
      field: 'description',
      message: 'It can be at most 1024 characters.',
    });
    expect(parseFieldError('[field argumentHint] x').field).toBe('argumentHint');
  });
  it('names no field for other errors', () => {
    expect(parseFieldError('This subagent comes with the app and cannot be changed here.')).toEqual({
      field: null,
      message: 'This subagent comes with the app and cannot be changed here.',
    });
    expect(parseFieldError('[step a] x').field).toBeNull();
  });
});

describe('identity', () => {
  it('knows its own names and nothing else', () => {
    expect(IDENTITY_COLORS).toHaveLength(8);
    expect(IDENTITY_ICONS).toHaveLength(24);
    expect(IDENTITY_COLORS.every(isIdentityColor)).toBe(true);
    expect(IDENTITY_ICONS.every(isIdentityIcon)).toBe(true);
    expect(isIdentityColor('teal')).toBe(false);
    expect(isIdentityIcon('Globe')).toBe(false);
  });
});
