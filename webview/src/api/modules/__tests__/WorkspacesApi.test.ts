import { beforeEach, describe, expect, it, vi } from 'vitest';
import { WorkspacesApi, isUnsupportedError } from '../WorkspacesApi';
import type { BridgeClient } from '../../bridge/BridgeClient';
import { MessageType } from '@/shared';

const stored = {
  id: 'w1', name: 'AI Bridge and site', mainProject: 'D:\\ai-bridge', linkedProjects: ['D:\\site'],
  readLinkedClaudeMd: true, createdAt: '2026-10-27T10:00:00Z', hidden: false,
};

const request = vi.fn();
const api = () => new WorkspacesApi({ request } as unknown as BridgeClient);

/** What the router answers for a type nobody handles: the bridge rejects with the ERROR text. */
const unknownType = (type: string) => new Error(`Unknown message type: ${type}`);

beforeEach(() => request.mockReset());

describe('isUnsupportedError', () => {
  it('recognises the router\'s unknown-type reply and nothing else', () => {
    expect(isUnsupportedError(unknownType('GET_WORKSPACES'))).toBe(true);
    expect(isUnsupportedError(new Error('Request 1 (GET_WORKSPACES) timed out'))).toBe(false);
    expect(isUnsupportedError('Unknown message type')).toBe(false);
  });
});

describe('list (GET_WORKSPACES)', () => {
  it('returns the workspaces as stored, hidden ones included, with the whole session map', async () => {
    request.mockResolvedValueOnce({
      status: 'ok',
      workspaces: [stored, { ...stored, id: 'w2', hidden: true }],
      sessions: { s1: 'w1' },
    });
    const result = await api().list();
    expect(request).toHaveBeenCalledWith(MessageType.GET_WORKSPACES, {});
    expect(result).toEqual({
      status: 'ok',
      workspaces: [stored, { ...stored, id: 'w2', hidden: true }],
      sessions: { s1: 'w1' },
    });
  });

  it('answers "unsupported" instead of throwing when the backend does not know the type', async () => {
    request.mockRejectedValueOnce(unknownType('GET_WORKSPACES'));
    await expect(api().list()).resolves.toEqual({ status: 'unsupported' });
  });

  it('answers "failed" for any other failure, with the reason', async () => {
    request.mockRejectedValueOnce(new Error('Request 7 (GET_WORKSPACES) timed out'));
    await expect(api().list()).resolves.toEqual({ status: 'failed', error: 'Request 7 (GET_WORKSPACES) timed out' });
  });

  it('answers "failed" for an error ACK', async () => {
    request.mockResolvedValueOnce({ status: 'error', error: 'workspaces.json is unreadable' });
    await expect(api().list()).resolves.toEqual({ status: 'failed', error: 'workspaces.json is unreadable' });
  });

  it('treats an empty body as no workspaces', async () => {
    request.mockResolvedValueOnce({ status: 'ok' });
    await expect(api().list()).resolves.toEqual({ status: 'ok', workspaces: [], sessions: {} });
  });
});

describe('create (CREATE_WORKSPACE)', () => {
  it('sends the name, the main project and the linked ones, and returns the stored workspace', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: stored });
    const result = await api().create({
      name: 'AI Bridge and site', mainProject: 'D:\\ai-bridge', linkedProjects: ['D:\\site'], readLinkedClaudeMd: false,
    });
    expect(request).toHaveBeenCalledWith(MessageType.CREATE_WORKSPACE, {
      name: 'AI Bridge and site', mainProject: 'D:\\ai-bridge', linkedProjects: ['D:\\site'], readLinkedClaudeMd: false,
    });
    expect(result).toEqual({ ok: true, workspace: stored });
  });

  it('leaves readLinkedClaudeMd off the payload when not given, so the backend default applies', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: stored });
    await api().create({ name: 'x', mainProject: '/m', linkedProjects: ['/l'] });
    expect(request.mock.calls[0][1]).not.toHaveProperty('readLinkedClaudeMd');
  });

  it('returns a validation error from the ACK for the dialog to show', async () => {
    request.mockResolvedValueOnce({ status: 'error', error: 'The main project may not be among the linked ones.' });
    await expect(api().create({ name: 'x', mainProject: '/m', linkedProjects: ['/m'] })).resolves.toEqual({
      ok: false, error: 'The main project may not be among the linked ones.',
    });
  });

  it('returns "unsupported" when the backend has no handler', async () => {
    request.mockRejectedValueOnce(unknownType('CREATE_WORKSPACE'));
    await expect(api().create({ name: 'x', mainProject: '/m', linkedProjects: ['/l'] })).resolves.toEqual({
      ok: false, error: 'Unknown message type: CREATE_WORKSPACE', unsupported: true,
    });
  });

  it('does not accept an ACK that carries no workspace', async () => {
    request.mockResolvedValueOnce({ status: 'ok' });
    const result = await api().create({ name: 'x', mainProject: '/m', linkedProjects: ['/l'] });
    expect(result.ok).toBe(false);
  });
});

describe('update (UPDATE_WORKSPACE)', () => {
  it('sends the id and only the fields that were given', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: { ...stored, name: 'Renamed' } });
    const result = await api().update({ id: 'w1', name: 'Renamed' });
    expect(request).toHaveBeenCalledWith(MessageType.UPDATE_WORKSPACE, { id: 'w1', name: 'Renamed' });
    expect(result).toMatchObject({ ok: true, workspace: { name: 'Renamed' } });
  });

  it('can change the linked projects and the CLAUDE.md switch together', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: stored });
    await api().update({ id: 'w1', linkedProjects: ['D:\\a', 'D:\\b'], readLinkedClaudeMd: false });
    expect(request).toHaveBeenCalledWith(MessageType.UPDATE_WORKSPACE, {
      id: 'w1', linkedProjects: ['D:\\a', 'D:\\b'], readLinkedClaudeMd: false,
    });
  });
});

describe('remove (DELETE_WORKSPACE)', () => {
  it('sends the id', async () => {
    request.mockResolvedValueOnce({ status: 'ok' });
    await expect(api().remove('w1')).resolves.toEqual({ ok: true });
    expect(request).toHaveBeenCalledWith(MessageType.DELETE_WORKSPACE, { id: 'w1' });
  });

  it('reports a refusal and an unknown type without throwing', async () => {
    request.mockResolvedValueOnce({ status: 'error', error: 'No such workspace' });
    await expect(api().remove('nope')).resolves.toEqual({ ok: false, error: 'No such workspace' });
    request.mockRejectedValueOnce(unknownType('DELETE_WORKSPACE'));
    await expect(api().remove('w1')).resolves.toMatchObject({ ok: false, unsupported: true });
  });
});

describe('linkProject (LINK_PROJECT)', () => {
  it('sends the chat, its main project and the project to add, with the save choice and name when given', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: { ...stored, hidden: true } });
    const result = await api().linkProject({
      sessionId: 's1', workingDir: 'D:\\ai-bridge', project: 'D:\\site', saveAsWorkspace: true, name: 'ai-bridge + site',
    });
    expect(request).toHaveBeenCalledWith(MessageType.LINK_PROJECT, {
      sessionId: 's1', workingDir: 'D:\\ai-bridge', project: 'D:\\site', saveAsWorkspace: true, name: 'ai-bridge + site',
    });
    expect(result).toMatchObject({ ok: true, workspace: { hidden: true } });
  });

  it('leaves the save choice and the name off when not given', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: stored });
    await api().linkProject({ sessionId: 's1', workingDir: '/m', project: '/l' });
    expect(request.mock.calls[0][1]).toEqual({ sessionId: 's1', workingDir: '/m', project: '/l' });
  });

  it('keeps an explicit "do not save" in the payload', async () => {
    request.mockResolvedValueOnce({ status: 'ok', workspace: stored });
    await api().linkProject({ sessionId: 's1', workingDir: '/m', project: '/l', saveAsWorkspace: false });
    expect(request.mock.calls[0][1]).toMatchObject({ saveAsWorkspace: false });
  });
});

describe('getGitState (GET_GIT_STATE)', () => {
  it('returns the branch and the change count', async () => {
    request.mockResolvedValueOnce({ status: 'ok', branch: 'main', changedFiles: 3 });
    await expect(api().getGitState('D:\\site')).resolves.toEqual({ branch: 'main', changedFiles: 3 });
    expect(request).toHaveBeenCalledWith(MessageType.GET_GIT_STATE, { workingDir: 'D:\\site' });
  });

  it('reads a missing branch as null and a missing count as zero', async () => {
    request.mockResolvedValueOnce({ status: 'ok', branch: null });
    await expect(api().getGitState('/x')).resolves.toEqual({ branch: null, changedFiles: 0 });
  });

  it('is null (nothing extra to show) for an error ACK, a failure or an unknown type', async () => {
    request.mockResolvedValueOnce({ status: 'error', error: 'boom' });
    await expect(api().getGitState('/x')).resolves.toBeNull();
    request.mockRejectedValueOnce(new Error('timed out'));
    await expect(api().getGitState('/x')).resolves.toBeNull();
    request.mockRejectedValueOnce(unknownType('GET_GIT_STATE'));
    await expect(api().getGitState('/x')).resolves.toBeNull();
  });
});
