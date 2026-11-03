import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { QueueStatusBanner } from '../QueueStatusBanner';
/** A queued task as these tests build and mutate it. */
interface MockTask { id: string; state: string; sessionId: string; userMessageId?: string; steering?: boolean }
const mocks = vi.hoisted(() => ({ send: vi.fn(), state: {} as { pendingTask?: MockTask | null; pendingTasks?: MockTask[]; [key: string]: unknown } }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, isConnected: true }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => mocks.state, useChatStreamMessages: () => mocks.state.messages }));
beforeEach(() => {
  vi.clearAllMocks(); mocks.send.mockResolvedValue({});
  mocks.state = {
    runtimeTask: { id: 'active-task', state: 'running', sessionId: 's' },
    pendingTask: { id: 'pending-task', state: 'queued', userMessageId: 'latest', sessionId: 's' },
    messages: [{ uuid: 'latest', type: 'user', message: { role: 'user', content: 'My latest instruction' }, deliveryState: 'queued' }],
  };
  mocks.state.pendingTasks = [mocks.state.pendingTask!];
  mocks.state.queuedMessages = [];
  mocks.state.runtimeTaskError = null;
  mocks.state.reloadRuntimeTasks = vi.fn();
});
it('shows the preview and cancels only its queued task', async () => {
  render(<QueueStatusBanner />);
  expect(screen.getByRole('status')).toHaveTextContent('Queued');
  expect(screen.getByText('My latest instruction')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: 'Remove from queue 1' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.CANCEL_QUEUED_TASK, { taskId: 'pending-task' }));
});
it('steers by backend task ID from the row itself and disables repeated clicks while sending', async () => {
  let resolve!: () => void;
  mocks.send.mockImplementation(() => new Promise<void>(done => { resolve = done; }));
  render(<QueueStatusBanner />);
  // Send now is on the row: no menu to open first.
  expect(screen.getByRole('button', { name: 'Message actions 1' })).toHaveAttribute('aria-expanded', 'false');
  fireEvent.click(screen.getByRole('button', { name: 'Send now' }));
  expect(screen.getByRole('button', { name: 'Send now' })).toBeDisabled();
  expect(screen.getByRole('button', { name: 'Remove from queue 1' })).toBeDisabled();
  expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.STEER_QUEUED_TASK, { taskId: 'pending-task' });
  resolve();
  await waitFor(() => expect(screen.getByRole('button', { name: 'Send now' })).toBeEnabled());
});
it.each(['waiting', 'compacting', 'continuing'])('keeps normal queuing during %s recovery', phase => {
  mocks.state.apiRecoveryStatus = { phase };
  render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Message actions 1' }));
  expect(screen.queryByRole('button', { name: 'Send now' })).not.toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Remove from queue 1' })).toBeEnabled();
});
it('names the row actions and keeps them reachable from the keyboard', () => {
  render(<QueueStatusBanner />);
  const row = screen.getByText('My latest instruction').closest('li')!;
  const buttons = Array.from(row.querySelectorAll('button'));
  expect(buttons.map(button => button.getAttribute('aria-label') ?? button.textContent))
    .toEqual(['Send now', 'Message actions 1', 'Remove from queue 1']);
  // Nothing takes a button out of the tab order: hover only changes how they look.
  expect(buttons.every(button => button.tabIndex === 0)).toBe(true);
  // One message has nothing to merge or reorder.
  expect(screen.queryByRole('button', { name: /Select message|Merge/ })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Message actions 1' }));
  expect(screen.getByRole('button', { name: 'Message actions 1' })).toHaveAttribute('aria-expanded', 'true');
  expect(row).toHaveAttribute('data-open', 'true');
});
it('shows the stop of a turn that is starting, not a queue removal', async () => {
  mocks.state.pendingTasks = [];
  mocks.state.runtimeTask = { id: 'starting-task', state: 'starting', userMessageId: 'latest', sessionId: 's' };
  render(<QueueStatusBanner />);
  expect(screen.getByRole('status', { name: 'Starting' })).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Send now' })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Stop 1' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.STOP_RUNTIME_TASK, { taskId: 'starting-task' }));
});
it('shows delivery state until the CLI consumes the message', () => {
  mocks.state.pendingTask!.steering = true;
  render(<QueueStatusBanner />);
  expect(screen.getByRole('status', { name: 'Delivering…' })).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Remove from queue 1' })).toBeDisabled();
});
it('does not offer steering for a globally queued session', () => {
  mocks.state.runtimeTask = mocks.state.pendingTask;
  render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Message actions 1' }));
  expect(screen.queryByRole('button', { name: 'Send now' })).not.toBeInTheDocument();
});
it('keeps an action failure visible even if the failed task leaves the queue', async () => {
  mocks.send.mockRejectedValue(new Error('Broken pipe'));
  const view = render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Send now' }));
  await screen.findByRole('alert');
  mocks.state.pendingTask = null;
  mocks.state.pendingTasks = [];
  view.rerender(<QueueStatusBanner />);
  expect(screen.getByRole('alert')).toHaveTextContent('Broken pipe');
});

function addMessages() {
  mocks.state.pendingTasks!.push(...['second', 'third'].map(id => ({ id, state: 'queued', userMessageId: id, sessionId: 's' })));
  mocks.state.queuedMessages = ['second', 'third'].map(id => ({ sessionId: 's', userMessageId: id, content: id }));
}
it('shows every message and reorders the full queue using keyboard-accessible actions', async () => {
  addMessages();
  render(<QueueStatusBanner />);
  expect(screen.getAllByRole('listitem')).toHaveLength(3);
  fireEvent.click(screen.getByRole('button', { name: 'Message actions 3' }));
  fireEvent.click(screen.getByRole('button', { name: 'Move up' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.REORDER_QUEUED_TASKS,
    { sessionId: 's', taskIds: ['pending-task', 'third', 'second'] }));
});
it('merges only selected messages in their visible order', async () => {
  addMessages();
  render(<QueueStatusBanner />);
  expect(screen.getByRole('button', { name: 'Merge selected messages' })).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: 'Select message 3' }));
  fireEvent.click(screen.getByRole('button', { name: 'Select message 1' }));
  fireEvent.click(screen.getByRole('button', { name: 'Merge selected messages' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.MERGE_QUEUED_TASKS,
    { sessionId: 's', taskIds: ['pending-task', 'third'] }));
});
it('collapses to a single preview and count without losing selections', () => {
  addMessages();
  render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Select message 2' }));
  fireEvent.click(screen.getAllByRole('button', { name: 'Collapse queue' })[0]);
  expect(screen.queryByRole('list')).not.toBeInTheDocument();
  expect(screen.getByRole('status')).toHaveTextContent('3');
  expect(screen.getByText('My latest instruction')).toBeVisible();
  fireEvent.click(screen.getAllByRole('button', { name: 'Expand queue' })[0]);
  expect(screen.getByRole('button', { name: 'Select message 2' })).toHaveAttribute('aria-pressed', 'true');
});
it('does not merge a selection that has already left the queue', () => {
  addMessages();
  const view = render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Select message 1' }));
  fireEvent.click(screen.getByRole('button', { name: 'Select message 2' }));
  mocks.state.pendingTasks = mocks.state.pendingTasks!.slice(1);
  view.rerender(<QueueStatusBanner />);
  expect(screen.getByRole('button', { name: 'Merge selected messages' })).toBeDisabled();
});

it('renders nothing when there are no tasks and no load error', () => {
  mocks.state.pendingTasks = [];
  mocks.state.pendingTask = null;
  mocks.state.runtimeTask = null;
  const { container } = render(<QueueStatusBanner />);
  expect(container).toBeEmptyDOMElement();
});
it('never presents an internal native child or a parked parent as an editable queued message', () => {
  mocks.state.pendingTasks = [{ id: 'child', sessionId: 'child', state: 'queued', native: { nativeTaskId: 'durable-child' } } as MockTask];
  mocks.state.runtimeTask = { id: 'root', sessionId: 's', state: 'waiting', slotHeld: false };
  const view = render(<QueueStatusBanner />);
  expect(view.container).toBeEmptyDOMElement();
  expect(screen.queryByRole('button', { name: /Send now|Move up|Merge/ })).not.toBeInTheDocument();
  mocks.state.pendingTasks = []; view.rerender(<QueueStatusBanner />);
  expect(view.container).toBeEmptyDOMElement();
});
it('shows a retry when the queued tasks could not be loaded, even with no tasks', () => {
  mocks.state.pendingTasks = [];
  mocks.state.pendingTask = null;
  mocks.state.runtimeTask = null;
  mocks.state.runtimeTaskError = 'No bridge available';
  render(<QueueStatusBanner />);
  expect(screen.getByRole('alert')).toHaveTextContent('Queued tasks could not be loaded.');
  // The raw transport message is not user text.
  expect(screen.queryByText('No bridge available')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  expect(mocks.state.reloadRuntimeTasks).toHaveBeenCalledTimes(1);
});
it('shows the load error above the queue when tasks are listed too', () => {
  mocks.state.runtimeTaskError = 'x';
  render(<QueueStatusBanner />);
  expect(screen.getByRole('alert')).toHaveTextContent('Queued tasks could not be loaded.');
  expect(screen.getByText('My latest instruction')).toBeVisible();
});
