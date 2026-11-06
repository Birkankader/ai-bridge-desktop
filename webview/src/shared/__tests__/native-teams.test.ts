import { describe, expect, it } from 'vitest';
import { parseTeamStepError } from '../native-teams';

describe('parseTeamStepError', () => {
  it('reads the step id and strips the prefix', () => {
    expect(parseTeamStepError('[step sql_2] The plan skeleton cannot be used: x')).toEqual({
      stepId: 'sql_2',
      message: 'The plan skeleton cannot be used: x',
    });
  });
  it('names no step for other errors', () => {
    expect(parseTeamStepError('A team template needs a name.')).toEqual({
      stepId: null,
      message: 'A team template needs a name.',
    });
  });
});
