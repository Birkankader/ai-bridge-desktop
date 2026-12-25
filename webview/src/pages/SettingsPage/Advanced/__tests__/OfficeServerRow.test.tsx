import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { OfficeServerRow } from '../OfficeServerRow';

const office = vi.hoisted(() => ({
  view: null as { customUrl: string | null; builtInUrl: string } | null,
  update: vi.fn(),
}));
vi.mock('@/pages/OfficePage/useOffice', () => ({ useOffice: () => office }));

const field = () => screen.getByRole('textbox', { name: 'Office server' });

describe('OfficeServerRow', () => {
  it('says whether this version has an address of its own only once the core told', () => {
    office.view = null;
    const { rerender } = render(<OfficeServerRow />);
    expect(field()).toBeDisabled();
    expect(screen.queryByText(/no address of its own/)).not.toBeInTheDocument();

    office.view = { customUrl: null, builtInUrl: 'http://office.example.com:7420' };
    rerender(<OfficeServerRow />);
    expect(screen.getByText(/own address is used: http:\/\/office\.example\.com:7420/)).toBeInTheDocument();
  });

  it('saves an address once on Enter and leaves the field usable meanwhile, so it keeps the focus', async () => {
    office.view = { customUrl: null, builtInUrl: '' };
    let done!: () => void;
    office.update.mockReturnValue(new Promise<void>(resolve => { done = resolve; }));
    render(<OfficeServerRow />);

    fireEvent.change(field(), { target: { value: ' http://office.example.com:7420 ' } });
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(field()).toBeEnabled();
    fireEvent.blur(field());
    expect(office.update).toHaveBeenCalledTimes(1);
    expect(office.update).toHaveBeenCalledWith({ url: 'http://office.example.com:7420' });

    await act(async () => done());
    expect(screen.getByRole('status')).toHaveTextContent('Saved.');
  });
});
