import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import { SettingRow } from '../common/SettingRow';

describe('SettingRow layout', () => {
  it('keeps a short control beside its label', () => {
    const { getByLabelText } = render(
      <SettingRow label="Endpoint"><input aria-label="Endpoint" /></SettingRow>,
    );
    const control = getByLabelText('Endpoint').closest('.workbench-setting-control') as HTMLElement;
    expect(control.className).not.toContain('w-full');
    expect(control.parentElement?.className).toContain('flex-wrap');
  });

  it('puts a long value on its own full-width line below the label', () => {
    const { getByLabelText } = render(
      <SettingRow stacked label="Endpoint"><input aria-label="Endpoint" /></SettingRow>,
    );
    const control = getByLabelText('Endpoint').closest('.workbench-setting-control') as HTMLElement;
    expect(control.className).toContain('w-full');
    const row = control.parentElement as HTMLElement;
    expect(row.className).toContain('flex-col');
    expect(row.className).not.toContain('flex-wrap');
  });
});
