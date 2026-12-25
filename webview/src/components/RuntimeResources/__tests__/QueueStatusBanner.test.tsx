import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { isEscapeLayerOpen } from '@/components/escapeLayer';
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
  expect(screen.getByRole('alert')).toHaveTextContent('The queued messages could not be loaded.');
  // The raw transport message is not user text.
  expect(screen.queryByText('No bridge available')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  expect(mocks.state.reloadRuntimeTasks).toHaveBeenCalledTimes(1);
});
it('shows the load error above the queue when tasks are listed too', () => {
  mocks.state.runtimeTaskError = 'x';
  render(<QueueStatusBanner />);
  expect(screen.getByRole('alert')).toHaveTextContent('The queued messages could not be loaded.');
  expect(screen.getByText('My latest instruction')).toBeVisible();
});

// --- editing a waiting message ----------------------------------------------------------------

const openActions = (n = 1) => fireEvent.click(screen.getByRole('button', { name: `Message actions ${n}` }));

it('edits the text of a waiting message and saves it by task ID', async () => {
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  const box = screen.getByRole('textbox', { name: 'Message text' });
  expect(box).toHaveValue('My latest instruction');
  fireEvent.change(box, { target: { value: 'A better instruction' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.UPDATE_QUEUED_TASK,
    { taskId: 'pending-task', content: 'A better instruction' }));
  await waitFor(() => expect(screen.queryByRole('textbox')).not.toBeInTheDocument());
});
it('keeps Save and Cancel next to the edit box, with its row actions out of the way', async () => {
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  expect(screen.queryByRole('button', { name: 'Message actions 1' })).not.toBeInTheDocument();
  expect(screen.getByRole('textbox', { name: 'Message text' })).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Save' })).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
});
it('saves an edit with Enter, adds a line with Shift+Enter and cancels with Escape', async () => {
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  const box = screen.getByRole('textbox', { name: 'Message text' });
  fireEvent.keyDown(box, { key: 'Enter', shiftKey: true });
  expect(mocks.send).not.toHaveBeenCalled();
  fireEvent.keyDown(box, { key: 'Escape' });
  expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  expect(mocks.send).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  fireEvent.keyDown(screen.getByRole('textbox', { name: 'Message text' }), { key: 'Enter' });
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.UPDATE_QUEUED_TASK,
    { taskId: 'pending-task', content: 'My latest instruction' }));
});
it('keeps what was typed when the message started before the edit was saved', async () => {
  mocks.send.mockRejectedValue(new Error('The message has already left the queue.'));
  mocks.state.restoreToComposer = vi.fn(() => true);
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Message text' }), { target: { value: 'Too late' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('The message started before your edit was saved. Your text is in the message box.');
  expect(mocks.state.restoreToComposer).toHaveBeenCalledExactlyOnceWith('Too late');
});
it('copies the text instead when the composer already has a draft', async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  mocks.send.mockRejectedValue(new Error('The message has already left the queue.'));
  mocks.state.restoreToComposer = vi.fn(() => false);
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Message text' }), { target: { value: 'Too late' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('The message started before your edit was saved. Your text was copied.');
  expect(writeText).toHaveBeenCalledExactlyOnceWith('Too late');
});
it('shows another refusal as it is and keeps the edit open', async () => {
  mocks.send.mockRejectedValue(new Error('A message needs text or an attachment.'));
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Message text' }), { target: { value: '' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('A message needs text or an attachment.');
  expect(screen.getByRole('textbox', { name: 'Message text' })).toBeInTheDocument();
});
it('offers no edit for a message that is being delivered', () => {
  mocks.state.pendingTask!.steering = true;
  render(<QueueStatusBanner />);
  openActions();
  expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
});

// --- stop and send ----------------------------------------------------------------------------

it('stops the reply and sends this message from the details of a row', async () => {
  render(<QueueStatusBanner />);
  openActions();
  const stopAndSend = screen.getByRole('button', { name: 'Stop and send' });
  expect(stopAndSend).toHaveAttribute('title', expect.stringContaining('Other queued messages keep waiting'));
  fireEvent.click(stopAndSend);
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.INTERRUPT_WITH_QUEUED_TASK, { taskId: 'pending-task' }));
});
it('offers Stop and send only while a reply of this chat runs and never for a slash command', () => {
  mocks.state.runtimeTask = { id: 'active-task', state: 'running', sessionId: 'other' };
  const view = render(<QueueStatusBanner />);
  openActions();
  expect(screen.queryByRole('button', { name: 'Stop and send' })).not.toBeInTheDocument();
  mocks.state.runtimeTask = { id: 'active-task', state: 'running', sessionId: 's' };
  mocks.state.queuedMessages = [{ sessionId: 's', userMessageId: 'latest', content: '/compact' }];
  view.rerender(<QueueStatusBanner />);
  expect(screen.queryByRole('button', { name: 'Stop and send' })).not.toBeInTheDocument();
  mocks.state.queuedMessages = [];
  view.rerender(<QueueStatusBanner />);
  expect(screen.getByRole('button', { name: 'Stop and send' })).toBeInTheDocument();
});

// --- messages held from before a restart ------------------------------------------------------

const held = (id: string, content: string, extra: Record<string, unknown> = {}) => ({
  sessionId: 's', userMessageId: id, content, queuedAt: '2026-11-06T10:00:00.000Z', heldAt: '2026-11-06T11:00:00.000Z', ...extra,
});
function holdTwo() {
  mocks.state.heldMessages = [held('h1', 'First held'), held('h2', 'Second held', { goal: 'tests pass' })];
  mocks.state.sendHeldMessage = vi.fn().mockResolvedValue(true);
}
it('lists held messages under their own heading, with the bar shown for them alone', () => {
  holdTwo();
  mocks.state.pendingTasks = [];
  mocks.state.pendingTask = null;
  mocks.state.runtimeTask = null;
  render(<QueueStatusBanner />);
  const section = document.querySelector('[data-held-messages]') as HTMLElement;
  expect(within(section).getByText('From before the restart')).toBeInTheDocument();
  expect(within(section).getByText(/Nothing is sent until you choose/)).toBeInTheDocument();
  expect(within(section).getAllByRole('listitem').map(item => item.textContent)).toEqual([expect.stringContaining('First held'), expect.stringContaining('Second held')]);
});
it('sends one held message, then the edited text of another, and never by itself', async () => {
  holdTwo();
  render(<QueueStatusBanner />);
  expect(mocks.state.sendHeldMessage).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: 'Send 1' }));
  await waitFor(() => expect(mocks.state.sendHeldMessage).toHaveBeenCalledExactlyOnceWith((mocks.state.heldMessages as unknown[])[0], undefined));
  fireEvent.click(screen.getByRole('button', { name: 'Edit 2' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'Message text' }), { target: { value: 'Second, reworded' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(screen.getByText('Second, reworded')).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: 'Send 2' }));
  await waitFor(() => expect(mocks.state.sendHeldMessage).toHaveBeenLastCalledWith((mocks.state.heldMessages as unknown[])[1], 'Second, reworded'));
  expect(mocks.send).not.toHaveBeenCalled();
});
it('removes a held message without sending it', async () => {
  holdTwo();
  render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Remove 2' }));
  await waitFor(() => expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.DELETE_NATIVE_HELD_MESSAGE, { sessionId: 's', userMessageId: 'h2' }));
  expect(mocks.state.sendHeldMessage).not.toHaveBeenCalled();
});
it('sends all held messages in order, one after the other, and stops at a refusal', async () => {
  holdTwo();
  const order: string[] = [];
  let release!: () => void;
  mocks.state.sendHeldMessage = vi.fn((message: { userMessageId: string }) => {
    order.push(message.userMessageId);
    return message.userMessageId === 'h1' ? new Promise<boolean>(done => { release = () => done(true); }) : Promise.resolve(false);
  });
  render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Send all' }));
  // The second waits for the first to be admitted.
  expect(order).toEqual(['h1']);
  expect(screen.getByRole('button', { name: 'Send all' })).toBeDisabled();
  release();
  await waitFor(() => expect(order).toEqual(['h1', 'h2']));
  await waitFor(() => expect(screen.getByRole('button', { name: 'Send all' })).toBeEnabled());
});

// --- the editor and the Escape key ---------------------------------------------------------------

it('lets Escape go back to the composer when the message being edited has started', () => {
  const view = render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  expect(isEscapeLayerOpen()).toBe(true);
  // The message started: its row is gone, and so is the claim on Escape.
  mocks.state.pendingTask = null;
  mocks.state.pendingTasks = [];
  mocks.state.runtimeTask = { id: 'pending-task', state: 'running', sessionId: 's' };
  view.rerender(<QueueStatusBanner />);
  expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  expect(isEscapeLayerOpen()).toBe(false);
});
it('lets Escape go back when the held message being edited was sent elsewhere', () => {
  holdTwo();
  const view = render(<QueueStatusBanner />);
  fireEvent.click(screen.getByRole('button', { name: 'Edit 1' }));
  expect(isEscapeLayerOpen()).toBe(true);
  mocks.state.heldMessages = [held('h2', 'Second held')];
  view.rerender(<QueueStatusBanner />);
  expect(isEscapeLayerOpen()).toBe(false);
});
it('offers no Send now or Remove over a row whose text is being edited', () => {
  render(<QueueStatusBanner />);
  expect(screen.getByRole('button', { name: 'Send now' })).toBeInTheDocument();
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  expect(screen.queryByRole('button', { name: 'Send now' })).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Remove from queue 1' })).not.toBeInTheDocument();
});
it('puts focus back on the row when an edit is cancelled', async () => {
  render(<QueueStatusBanner />);
  openActions();
  fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
  fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  await waitFor(() => expect(screen.getByRole('button', { name: 'Message actions 1' })).toHaveFocus());
});
it('announces the held messages that came back', () => {
  holdTwo();
  render(<QueueStatusBanner />);
  const section = document.querySelector('[data-held-messages]') as HTMLElement;
  expect(within(section).getByRole('status')).toHaveTextContent('From before the restart: 2');
});
