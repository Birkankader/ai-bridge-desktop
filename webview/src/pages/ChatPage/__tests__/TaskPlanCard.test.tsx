import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MessageType, type NativeTaskPlan } from '@/shared';
import { TaskPlanCard } from '../PermissionBanner/TaskPlanCard';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';
import { chooseValue } from '@/components/Select/__tests__/choose';

const bridge = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@/api/bridge/BridgeClient', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/BridgeClient')>()),
  getBridgeClient: () => ({ request: bridge.request }),
}));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.useRealTimers();
});

const step = (id: string, patch: Partial<NativeTaskPlan['steps'][number]> = {}) => ({
  id, title: `Step ${id}`, prompt: `Do ${id}`, context: '', scope: [] as string[], read_only: false,
  depends_on: [] as string[], base: 'source', locked: false, ...patch,
});

const plan = (): NativeTaskPlan => ({
  goal: 'Make the map fast',
  steps: [
    step('a', { scope: ['src/map/**'] }),
    step('b', { scope: ['src/map/layer.ts'] }),
    step('c', { depends_on: ['a'], base: 'a' }),
  ],
});

const permission = (patch: Partial<PendingPermission> = {}): PendingPermission => ({
  runId: 'run-1',
  sessionId: 's1',
  controlRequestId: 'request-1',
  toolName: 'propose_task_plan',
  toolUseId: 'call-1',
  input: {},
  nativePreview: {
    tool: 'propose_task_plan', title: 'Make the map fast', plan: plan(),
    warnings: [{ kind: 'scope', steps: ['a', 'b'] }],
    agents: [{ name: 'reviewer', description: 'Reads and reviews', readOnly: true }, { name: 'postgis', description: 'Writes SQL', readOnly: false }],
    parallelLimit: 3,
  },
  riskLevel: 'low',
  description: '',
  ...patch,
});

const stepOf = (id: string) => document.querySelector(`[data-plan-step="${id}"]`) as HTMLElement;
const order = () => Array.from(document.querySelectorAll('[data-plan-step]')).map(node => node.getAttribute('data-plan-step'));

describe('TaskPlanCard', () => {
  it('shows the plan, its overlap warning and approves it unchanged', () => {
    const onApprove = vi.fn();
    render(<TaskPlanCard permission={permission()} onApprove={onApprove} onReject={vi.fn()} />);
    expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('Run this plan of tasks?');
    expect(screen.getByLabelText('Goal')).toHaveValue('Make the map fast');
    expect(screen.getByText(/Steps a and b may change the same files at the same time/)).toBeInTheDocument();
    expect(order()).toEqual(['a', 'b', 'c']);
    // A step that waits for another can start from its result.
    expect(within(stepOf('c')).getByRole('combobox', { name: 'Starts from' })).toHaveValue('a');
    // An id is code, drawn left to right in every language.
    expect(within(stepOf('a')).getByText('a')).toHaveAttribute('dir', 'ltr');
    // Each answer shows its number key, as on every approval card.
    expect(screen.getByRole('button', { name: '2 Reject' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '1 Approve and run' }));
    expect(onApprove).toHaveBeenCalledWith(plan());
    expect(bridge.request).not.toHaveBeenCalled();
  });

  it('sends the plan as the user changed it, and asks the core about every edit', async () => {
    vi.useFakeTimers();
    bridge.request.mockResolvedValue({ status: 'ok', warnings: [] });
    const onApprove = vi.fn();
    render(<TaskPlanCard permission={permission()} onApprove={onApprove} onReject={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('Title of step b'), { target: { value: 'Rename the layer' } });
    chooseValue(within(stepOf('b')).getByRole('combobox', { name: 'Subagent' }), 'reviewer');
    // A read-only agent's task only reads: the box is ticked and cannot be cleared.
    expect(within(stepOf('b')).getByRole('checkbox', { name: 'Only reads' })).toBeChecked();
    expect(within(stepOf('b')).getByRole('checkbox', { name: 'Only reads' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Lock step a so a later plan keeps it' }));
    expect(screen.getByRole('button', { name: 'Unlock step a' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Move step c up' }));
    expect(order()).toEqual(['a', 'c', 'b']);
    fireEvent.change(stepOf('a').querySelector('[data-plan-scope="a"]')!, { target: { value: 'src/map/**\n\n docs/a.md ' } });
    await act(async () => { await vi.advanceTimersByTimeAsync(300); });
    // Edits close together are one check, with the plan as it is now.
    expect(bridge.request).toHaveBeenCalledTimes(1);
    expect(bridge.request).toHaveBeenCalledWith(MessageType.CHECK_NATIVE_TASK_PLAN, expect.objectContaining({ requestId: 'request-1' }));
    expect(screen.queryByText(/Steps a and b may change/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Approve and run/ }));
    const sent = onApprove.mock.calls[0][0] as NativeTaskPlan;
    expect(sent.steps.map(s => s.id)).toEqual(['a', 'c', 'b']);
    expect(sent.steps[0]).toMatchObject({ locked: true, scope: ['src/map/**', 'docs/a.md'] });
    expect(sent.steps[2]).toMatchObject({ title: 'Rename the layer', agent: 'reviewer' });
  });

  it('shows why the core would refuse the plan, and a deleted step is no longer waited for', async () => {
    vi.useFakeTimers();
    bridge.request.mockRejectedValue(new Error('Step b has no instructions'));
    const onApprove = vi.fn();
    render(<TaskPlanCard permission={permission()} onApprove={onApprove} onReject={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('Title of step b'), { target: { value: 'B again' } });
    await act(async () => { await vi.advanceTimersByTimeAsync(300); });
    expect(screen.getByRole('status')).toHaveTextContent('This plan cannot run as it is: Step b has no instructions');
    fireEvent.click(screen.getByRole('button', { name: 'Delete step a' }));
    expect(order()).toEqual(['b', 'c']);
    // C waited for A and started from it; now it waits for nothing and starts from the project.
    expect(within(stepOf('c')).queryByRole('combobox', { name: 'Starts from' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Add a step' }));
    expect(order()).toEqual(['b', 'c', 'step-3']);
    fireEvent.click(screen.getByRole('button', { name: /Approve and run/ }));
    const sent = onApprove.mock.calls[0][0] as NativeTaskPlan;
    expect(sent.steps[1]).toMatchObject({ id: 'c', depends_on: [], base: 'source' });
    expect(sent.steps[2]).toMatchObject({ id: 'step-3', title: '', prompt: '' });
  });

  it('saves the plan as it is on the card as a team template, and the card still waits', async () => {
    bridge.request.mockResolvedValue({ template: {}, templates: [] });
    const onApprove = vi.fn();
    const onReject = vi.fn();
    const asked = permission();
    const shown = (asked.nativePreview as { plan: NativeTaskPlan }).plan;
    shown.steps[1].agent = 'postgis';
    shown.max_parallel = 2;
    render(<TaskPlanCard permission={asked} onApprove={onApprove} onReject={onReject} />);
    fireEvent.click(screen.getByRole('button', { name: 'Save as team template' }));
    const name = screen.getByRole('textbox', { name: 'Template name' });
    fireEvent.change(name, { target: { value: 'Map team' } });
    // Enter and Escape in the name belong to the name, not to the card.
    fireEvent.keyDown(name, { key: 'Enter' });
    await act(async () => {});
    expect(bridge.request).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, expect.objectContaining({ name: 'Map team', agents: ['postgis'], maxParallel: 2 }));
    expect(screen.getByText('Saved as the team template Map team.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save as team template' }));
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Template name' }), { key: 'Escape' });
    expect(screen.queryByRole('textbox', { name: 'Template name' })).not.toBeInTheDocument();
    expect(onApprove).not.toHaveBeenCalled();
    expect(onReject).not.toHaveBeenCalled();
  });

  it('shows a refused save without the step prefix of the core', async () => {
    bridge.request.mockRejectedValue(new Error('[step b] Step b needs a title.'));
    render(<TaskPlanCard permission={permission()} onApprove={vi.fn()} onReject={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Save as team template' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Template name' }), { target: { value: 'Map team' } });
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Template name' }), { key: 'Enter' });
    await act(async () => {});
    const alert = document.querySelector('[data-plan-template] [role="alert"]') as HTMLElement;
    expect(alert).toHaveTextContent(/^Step b needs a title\.$/);
  });

  it('offers to open the saved team in Teams', async () => {
    bridge.request.mockResolvedValue({ template: { id: 'team-9' }, templates: [] });
    const opened = vi.fn();
    window.addEventListener('open-teams', opened);
    render(<TaskPlanCard permission={permission()} onApprove={vi.fn()} onReject={vi.fn()} />);
    expect(screen.queryByRole('button', { name: 'Open in Teams' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save as team template' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Template name' }), { target: { value: 'Map team' } });
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Template name' }), { key: 'Enter' });
    await act(async () => {});
    fireEvent.click(screen.getByRole('button', { name: 'Open in Teams' }));
    expect(opened).toHaveBeenCalledTimes(1);
    expect((opened.mock.calls[0][0] as CustomEvent).detail).toEqual({ teamId: 'team-9' });
    window.removeEventListener('open-teams', opened);
  });

  it('rejects with the reason typed, with the button and with Escape', () => {
    const onReject = vi.fn();
    render(<TaskPlanCard permission={permission({ error: 'This plan is no longer open.' })} onApprove={vi.fn()} onReject={onReject} />);
    expect(screen.getByRole('alert')).toHaveTextContent('This plan is no longer open.');
    const reason = screen.getByPlaceholderText('Tell the agent what to change');
    fireEvent.change(reason, { target: { value: 'Split step b in two' } });
    fireEvent.keyDown(reason, { key: 'Enter' });
    expect(onReject).toHaveBeenLastCalledWith('Split step b in two');
    fireEvent.click(screen.getByRole('button', { name: /Reject/ }));
    expect(onReject).toHaveBeenLastCalledWith(undefined);
    fireEvent.keyDown(screen.getByRole('button', { name: /Approve and run/ }), { key: 'Escape' });
    expect(onReject).toHaveBeenCalledTimes(3);
  });
});
