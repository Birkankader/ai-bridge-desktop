import { describe, expect, it } from 'vitest';
import { deliveryFor, isAltEnterSend } from '../sendDelivery';
import { shouldSubmitOnEnter } from '../shouldSubmitOnEnter';

describe('deliveryFor', () => {
  it.each([
    // [altKey, active, setting, delivery]
    [false, false, 'queue', undefined],
    [false, false, 'steer', undefined],
    [false, false, 'interrupt', undefined],
    [true, false, 'queue', undefined],
    [true, false, 'interrupt', undefined],
    [false, true, 'queue', undefined],
    [false, true, undefined, undefined],
    [false, true, 'steer', 'steer'],
    [false, true, 'interrupt', 'interrupt'],
    [true, true, 'queue', 'interrupt'],
    [true, true, 'steer', 'interrupt'],
    [true, true, 'interrupt', 'interrupt'],
    [true, true, undefined, 'interrupt'],
  ] as const)('alt %s, reply running %s, setting %s -> %s', (altKey, active, setting, expected) => {
    expect(deliveryFor({ altKey, active }, setting)).toBe(expected);
  });
});

describe('isAltEnterSend', () => {
  const press = (init: Partial<Parameters<typeof isAltEnterSend>[0]> = {}) => ({
    key: 'Enter', keyCode: 13, altKey: true, shiftKey: false, ctrlKey: false, metaKey: false,
    isComposing: false, isMobile: false, ...init,
  });

  it('sends on Alt+Enter, found by key or by keyCode', () => {
    expect(isAltEnterSend(press())).toBe(true);
    expect(isAltEnterSend(press({ key: 'Unidentified' }))).toBe(true);
  });

  it('is not Alt+Enter with another modifier, without Alt, on another key, while composing or on a phone', () => {
    expect(isAltEnterSend(press({ altKey: false }))).toBe(false);
    expect(isAltEnterSend(press({ shiftKey: true }))).toBe(false);
    expect(isAltEnterSend(press({ ctrlKey: true }))).toBe(false);
    expect(isAltEnterSend(press({ metaKey: true }))).toBe(false);
    expect(isAltEnterSend(press({ key: 'a', keyCode: 65 }))).toBe(false);
    expect(isAltEnterSend(press({ isComposing: true }))).toBe(false);
    expect(isAltEnterSend(press({ isMobile: true }))).toBe(false);
  });

  it('sends where the Ctrl+Enter send key setting would only add a line', () => {
    const event = press();
    expect(shouldSubmitOnEnter(event, true)).toBe(false);
    expect(isAltEnterSend(event)).toBe(true);
  });
});
