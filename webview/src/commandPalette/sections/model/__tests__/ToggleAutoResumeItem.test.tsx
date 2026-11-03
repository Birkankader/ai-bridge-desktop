import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { AutoResumeOverrideProvider, useAutoResumeOverride } from '@/contexts/AutoResumeOverrideContext';
import { PanelItemComponent } from '@/commandPalette/ui/PanelItemComponent';
import type { ActionItem } from '@/types/commandPalette';
import { PanelItemType } from '@/types/commandPalette';

let sessionId: string | null = 'session-a';
let workingDirectory: string | null = '/project-a';
// The default a session starts from. The app's is always on; these tests also run the
// override against an off default, so each direction of a toggle is covered.
let globalDefault: boolean | undefined = false;
const createdSessions = new Set<string>();

vi.mock('@/contexts/AutoResumeOverrideContext', async (importOriginal) => ({
  ...await importOriginal<typeof import('@/contexts/AutoResumeOverrideContext')>(),
  get AUTO_RESUME_DEFAULT() { return globalDefault ?? true; },
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({
    currentSessionId: sessionId,
    workingDirectory,
    isNewlyCreatedSession: (id: string) => createdSessions.has(id),
  }),
}));

import { createToggleAutoResumeItem } from '../ToggleAutoResumeItem';

const command = createToggleAutoResumeItem();
const execute = vi.fn(() => command.execute());
const row: ActionItem = {
  id: command.id,
  label: command.label,
  type: PanelItemType.Action,
  disabled: command.disabled,
  valueComponent: command.valueComponent,
  action: execute,
};

function Harness({ showMenu = true }: { showMenu?: boolean }) {
  return (
    <AutoResumeOverrideProvider>
      {showMenu && <PanelItemComponent item={row} isSelected onClick={() => {}} onExecute={execute} />}
      <EffectivePreference />
    </AutoResumeOverrideProvider>
  );
}

function EffectivePreference() {
  const { getOverride } = useAutoResumeOverride();
  return <output data-testid="effective">{String(getOverride(sessionId) ?? globalDefault ?? true)}</output>;
}

const savedKey = (project = '/project-a', id = 'session-a') =>
  `aibridge:auto-resume:${JSON.stringify([project, id])}`;

beforeEach(() => {
  sessionId = 'session-a';
  workingDirectory = '/project-a';
  globalDefault = false;
  createdSessions.clear();
  execute.mockClear();
  localStorage.clear();
});

afterEach(() => vi.restoreAllMocks());

describe('auto-resume session toggle', () => {
  it('starts enabled when unset and saves a session opt-out without changing the global default', () => {
    globalDefault = undefined;
    render(<Harness />);
    expect(screen.getByRole('switch')).toBeChecked();
    fireEvent.click(screen.getByRole('switch'));
    expect(screen.getByRole('switch')).not.toBeChecked();
    expect(localStorage.getItem(savedKey())).toBe('false');
    expect(globalDefault).toBeUndefined();
  });

  it('updates the session once when the switch is clicked inside the real palette row', () => {
    const save = vi.spyOn(localStorage, 'setItem');
    render(<Harness />);
    fireEvent.click(screen.getByRole('switch', { name: command.label }));
    expect(screen.getByRole('switch')).toBeChecked();
    expect(execute).not.toHaveBeenCalled();
    expect(save).toHaveBeenCalledExactlyOnceWith(savedKey(), 'true');
  });

  it('toggles once for each row click and command palette execution', async () => {
    render(<Harness />);
    fireEvent.click(screen.getByText(command.label));
    expect(execute).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('switch')).toBeChecked();
    await act(() => command.execute());
    expect(screen.getByRole('switch')).not.toBeChecked();
    await act(() => command.execute());
    expect(screen.getByRole('switch')).toBeChecked();
  });

  it('toggles once with Enter and Space on the focused switch', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    screen.getByRole('switch').focus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('switch')).toBeChecked();
    await user.keyboard(' ');
    expect(screen.getByRole('switch')).not.toBeChecked();
    expect(execute).not.toHaveBeenCalled();
  });

  it('accepts a draft choice before the first message and keeps it when the menu reopens', () => {
    sessionId = null;
    const view = render(<Harness />);
    expect(screen.getByRole('switch')).toBeEnabled();
    fireEvent.click(screen.getByRole('switch'));
    view.rerender(<Harness showMenu={false} />);
    expect(screen.getByTestId('effective')).toHaveTextContent('true');
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).toBeChecked();
    expect(localStorage.length).toBe(0);
  });

  it.each([true, false])('carries draft override %s into its newly created session and persists it', (value) => {
    sessionId = null;
    globalDefault = !value;
    const view = render(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    createdSessions.add('new-session');
    sessionId = 'new-session';
    view.rerender(<Harness />);
    expect(screen.getByTestId('effective')).toHaveTextContent(String(value));
    expect(localStorage.getItem(savedKey('/project-a', 'new-session'))).toBe(String(value));
    view.unmount();
    render(<Harness />);
    expect(screen.getByTestId('effective')).toHaveTextContent(String(value));
  });

  it('does not apply a draft choice to an existing session or a later fresh draft', () => {
    sessionId = null;
    const view = render(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    sessionId = 'existing-session';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
    expect(localStorage.length).toBe(0);
    sessionId = null;
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('does not apply a later draft choice to a revisited session created earlier in this tab', () => {
    sessionId = null;
    const view = render(<Harness />);
    createdSessions.add('created-earlier');
    sessionId = 'created-earlier';
    view.rerender(<Harness />);
    sessionId = null;
    view.rerender(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    sessionId = 'created-earlier';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('leaves unrelated sessions and the next fresh draft at the global default', () => {
    const view = render(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    sessionId = 'session-b';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
    sessionId = 'session-a';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).toBeChecked();
    sessionId = null;
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('keeps an unsent draft choice local to its tab and project', () => {
    sessionId = null;
    const view = render(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    view.unmount();
    const secondTab = render(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
    fireEvent.click(screen.getByRole('switch'));
    workingDirectory = '/project-b';
    secondTab.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('restores persisted false overrides without leaking to the same session ID in another project', () => {
    globalDefault = true;
    localStorage.setItem(savedKey(), 'false');
    const view = render(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
    workingDirectory = '/project-b';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).toBeChecked();
    workingDirectory = '/project-a';
    view.rerender(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
  });

  it('ignores malformed storage and still toggles when reads or writes are unavailable', () => {
    localStorage.setItem(savedKey(), '{malformed');
    const view = render(<Harness />);
    expect(screen.getByRole('switch')).not.toBeChecked();
    view.unmount();
    vi.spyOn(localStorage, 'getItem').mockImplementation(() => { throw new Error('denied'); });
    vi.spyOn(localStorage, 'setItem').mockImplementation(() => { throw new Error('denied'); });
    render(<Harness />);
    fireEvent.click(screen.getByRole('switch'));
    expect(screen.getByRole('switch')).toBeChecked();
  });
});
