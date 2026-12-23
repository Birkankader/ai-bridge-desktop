import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { chooseValue } from '@/components/Select/__tests__/choose';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { VoiceLiveFields } from '../VoiceLiveFields';

const show = (config: Partial<VoiceConfig>, works = true) => {
  const set = vi.fn();
  render(<VoiceLiveFields config={{ liveModel: '', liveProfileId: null, ...config } as VoiceConfig} works={works}
    profiles={[{ id: 'a', name: 'Work' }]} set={set} />);
  return set;
};

describe('VoiceLiveFields', () => {
  it('is off until a model has a name', () => {
    const set = show({});
    expect(screen.queryByRole('combobox')).toBeNull();
    const field = screen.getByRole('textbox', { name: 'Live model' });
    fireEvent.change(field, { target: { value: ' live-1 ' } });
    fireEvent.blur(field);
    expect(set).toHaveBeenCalledWith({ liveModel: 'live-1' });
  });

  it('takes a provider of its own, and says when that one cannot', () => {
    const set = show({ liveModel: 'live-1' }, false);
    expect(screen.getByText(/has no live connection/)).toBeInTheDocument();
    chooseValue(screen.getByRole('combobox', { name: 'Provider of the live model' }), 'a');
    expect(set).toHaveBeenCalledWith({ liveProfileId: 'a' });
  });
});
