import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render } from '@testing-library/react';

const harness = vi.hoisted(() => ({ current: 'native' as 'native' | 'claude' }));
vi.mock('@/hooks/useChatHarness', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/hooks/useChatHarness')>();
  return { ...actual, useChatHarness: () => harness.current };
});
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: {
  models: [{ value: 'glm-5.2-mayi', displayName: 'glm-5.2-mayi', description: 'Configured native model' }],
  capabilities: { modelSwitch: false },
} } } }) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'glm-5.2-mayi' }));
vi.mock('@/hooks/useModelSwitch', () => ({ useModelSwitch: () => vi.fn() }));
vi.mock('@/hooks/useVersionInfo', () => ({ useVersionInfo: () => ({ cliVersion: null }) }));
vi.mock('@/contexts/FableProbeContext', () => ({ useFableProbe: () => ({ probedAvailable: false }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ appendMessage: vi.fn() }) }));

import { ModelTag } from '../ModelTag';

beforeEach(() => { harness.current = 'native'; });
afterEach(cleanup);

describe('model chip', () => {
  it('is a fact, not a button, when this chat cannot switch models', () => {
    const { container } = render(<ModelTag open={false} />);
    const chip = container.querySelector('[data-model-chip="fixed"]');
    expect(chip).not.toBeNull();
    expect(chip?.tagName).toBe('SPAN');
    // No press, no pointer, no hover: nothing that reads as a control.
    expect(container.querySelector('button')).toBeNull();
    expect(chip?.className).not.toContain('cursor-pointer');
    // The whole label lives in the tooltip, and it says where the model comes from.
    expect(chip).toHaveAttribute('title', expect.stringContaining('glm-5.2-mayi'));
    expect(chip?.getAttribute('title')).toContain('AI Bridge connection');
  });
});
