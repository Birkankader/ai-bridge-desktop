import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  settings: {} as Record<string, unknown>,
  scopeSettings: {} as Record<string, unknown>,
  save: vi.fn(),
  reset: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    scope: state.scope, settings: state.settings, scopeSettings: state.scopeSettings,
    updateSetting: state.save, resetToGlobal: state.reset,
  }),
}));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => false }));

import { ModelListRow, parseModelList } from '../ModelListRow';

const field = () => screen.getByRole('textbox', { name: 'Text-only models' });
const draw = () => render(
  <ModelListRow settingKey={SettingKey.TEXT_ONLY_MODELS} label="Text-only models" description="Which" placeholder="my-model, my-*" />,
);
const type = (text: string) => {
  fireEvent.change(field(), { target: { value: text } });
  fireEvent.blur(field());
};

beforeEach(() => {
  vi.clearAllMocks();
  state.scope = 'global';
  state.settings = {};
  state.scopeSettings = {};
});

describe('parseModelList', () => {
  it('splits on commas, trims, and drops empties and repeats', () => {
    expect(parseModelList(' glm-5.3-flash, glm-* ,, glm-5.3-flash ')).toEqual(['glm-5.3-flash', 'glm-*']);
    expect(parseModelList('')).toEqual([]);
  });
});

describe('ModelListRow', () => {
  it('saves an emptied list for all projects as an empty one', () => {
    state.scopeSettings = { [SettingKey.TEXT_ONLY_MODELS]: ['glm-*'] };
    draw();
    expect(field()).toHaveValue('glm-*');
    type('');
    expect(state.save).toHaveBeenCalledWith(SettingKey.TEXT_ONLY_MODELS, []);
    expect(state.reset).not.toHaveBeenCalled();
  });

  it('shows a project the list for all projects in grey, and goes back to it when emptied', () => {
    state.scope = 'project';
    state.settings = { [SettingKey.TEXT_ONLY_MODELS]: ['glm-*', 'qwen-*'] };
    const following = draw();
    expect(field()).toHaveValue('');
    expect(field()).toHaveAttribute('placeholder', 'glm-*, qwen-*');
    type('my-model');
    expect(state.save).toHaveBeenCalledWith(SettingKey.TEXT_ONLY_MODELS, ['my-model']);
    following.unmount();

    state.scopeSettings = { [SettingKey.TEXT_ONLY_MODELS]: ['my-model'] };
    draw();
    type(' ');
    expect(state.reset).toHaveBeenCalledWith(SettingKey.TEXT_ONLY_MODELS);
    expect(state.save).toHaveBeenCalledTimes(1);
  });
});
