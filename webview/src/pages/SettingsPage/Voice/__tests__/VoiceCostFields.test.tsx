import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { VoiceCostFields } from '../VoiceCostFields';

const show = (config: Partial<VoiceConfig>, cost: number | null = null) => {
  const set = vi.fn();
  render(<VoiceCostFields config={{ priceRead: 0, priceWritten: 0, costLimit: 0, ...config } as VoiceConfig} cost={cost} set={set} />);
  return set;
};
const type = (name: string, text: string) => {
  const field = screen.getByRole('textbox', { name });
  fireEvent.change(field, { target: { value: text } });
  fireEvent.blur(field);
  return field;
};

describe('VoiceCostFields', () => {
  it('offers the limit once there is a price, and takes a comma', () => {
    const set = show({});
    expect(screen.queryByRole('textbox', { name: 'Limit in money' })).toBeNull();
    type('Price of a million tokens read', '0,5');
    expect(set).toHaveBeenCalledWith({ priceRead: 0.5 });
  });

  it('says what was spent and saves the limit', () => {
    const set = show({ priceRead: 0.5, priceWritten: 2 }, 0.01234);
    expect(screen.getByText(/Used now: 0\.0123\./)).toBeInTheDocument();
    type('Limit in money', '1.5');
    expect(set).toHaveBeenCalledWith({ costLimit: 1.5 });
  });

  it('drops the limit with the last price', () => {
    const set = show({ priceRead: 0.5, costLimit: 1 });
    type('Price of a million tokens read', '');
    expect(set).toHaveBeenCalledWith({ priceRead: 0, costLimit: 0 });
  });

  it('puts back what it had when the text is no amount', () => {
    const set = show({ priceRead: 0.5 });
    expect(type('Price of a million tokens read', 'cheap')).toHaveValue('0.5');
    type('Price of a million tokens read', '-1');
    expect(set).not.toHaveBeenCalled();
  });
});
