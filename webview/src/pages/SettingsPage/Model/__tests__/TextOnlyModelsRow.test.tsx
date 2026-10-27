import { describe, expect, it } from 'vitest';
import { parseModelList } from '../TextOnlyModelsRow';

describe('parseModelList', () => {
  it('splits on commas, trims, and drops empties and repeats', () => {
    expect(parseModelList(' glm-5.3-flash, glm-* ,, glm-5.3-flash ')).toEqual(['glm-5.3-flash', 'glm-*']);
    expect(parseModelList('')).toEqual([]);
  });
});
