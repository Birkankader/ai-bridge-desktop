import { beforeEach, describe, expect, it, vi } from 'vitest';
import { SessionsApi } from '../SessionsApi';
import type { BridgeClient } from '../../bridge/BridgeClient';
import { MessageType } from '@/shared';

const request = vi.fn();
const api = () => new SessionsApi({ request } as unknown as BridgeClient, () => ({ workingDir: '/default' }));

beforeEach(() => {
  request.mockReset();
  request.mockResolvedValue({ sessions: [] });
});

describe('GET_SESSIONS in a workspace', () => {
  it('names the workspace, with its main project as the working directory', async () => {
    await api().index('D:\\ai-bridge', false, { limit: 30 }, 'w1');
    expect(request).toHaveBeenCalledWith(MessageType.GET_SESSIONS, {
      workingDir: 'D:\\ai-bridge', includeNested: false, limit: 30, workspaceId: 'w1',
    });
  });

  it('is exactly the old payload for a project: no workspaceId key at all', async () => {
    await api().index('/p', true, { limit: 30 });
    expect(request.mock.calls[0][1]).toEqual({ workingDir: '/p', includeNested: true, limit: 30 });
    expect(request.mock.calls[0][1]).not.toHaveProperty('workspaceId');
  });

  it('treats a null or empty workspace as none', async () => {
    await api().index('/p', false, undefined, null);
    await api().index('/p', false, undefined, '');
    expect(request.mock.calls[0][1]).not.toHaveProperty('workspaceId');
    expect(request.mock.calls[1][1]).not.toHaveProperty('workspaceId');
  });

  it('carries the workspace on every page of the list', async () => {
    await api().index('/m', false, { offset: 30, limit: 30 }, 'w1');
    expect(request.mock.calls[0][1]).toMatchObject({ offset: 30, limit: 30, workspaceId: 'w1' });
  });
});

describe('GET_SESSIONS archived', () => {
  it('sends archived only when it is given', async () => {
    await api().index('/p', false, { limit: 20 }, null, 'only');
    await api().index('/p', false, { limit: 20 }, null, 'hide');
    await api().index('/p', false, { limit: 20 });
    expect(request.mock.calls[0][1]).toEqual({ workingDir: '/p', includeNested: false, limit: 20, archived: 'only' });
    expect(request.mock.calls[1][1]).toMatchObject({ archived: 'hide' });
    expect(request.mock.calls[2][1]).toEqual({ workingDir: '/p', includeNested: false, limit: 20 });
    expect(request.mock.calls[2][1]).not.toHaveProperty('archived');
  });
});

describe('CREATE_SESSION', () => {
  it('sends workspaceId for a chat started in a workspace', async () => {
    await api().create('w1');
    expect(request).toHaveBeenCalledWith(MessageType.CREATE_SESSION, { workspaceId: 'w1' });
  });

  it('keeps the empty payload for a chat in a project', async () => {
    await api().create();
    await api().create(null);
    expect(request).toHaveBeenNthCalledWith(1, MessageType.CREATE_SESSION, {});
    expect(request).toHaveBeenNthCalledWith(2, MessageType.CREATE_SESSION, {});
  });
});
