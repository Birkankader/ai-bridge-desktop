import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';
import { AttachmentType, TeamAttachment, attachmentFromPayload } from '@/types';

const mocks = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send }) }));

import { AttachMenu } from '../AttachMenu';
import { AttachmentPreview } from '../AttachmentPreview';

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const menu = (addTeamAttachment?: (id: string, name: string) => void) => (
  <AttachMenu
    addImageAttachment={vi.fn()}
    addFileAttachment={vi.fn()}
    addFolderAttachment={vi.fn()}
    addTeamAttachment={addTeamAttachment}
    isOpen
    onClose={vi.fn()}
  />
);

describe('a team template on a message', () => {
  it('is listed in the attach menu of a built-in chat and attached by its id', async () => {
    mocks.send.mockResolvedValue({ templates: [{ id: 't1', name: 'GIS review', description: 'Review the map', agents: [], createdAt: null, updatedAt: null }] });
    const add = vi.fn();
    render(menu(add));
    fireEvent.click(await screen.findByRole('button', { name: 'GIS review' }));
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TEAM_TEMPLATES, {});
    expect(add).toHaveBeenCalledWith('t1', 'GIS review');
  });

  it('says how to make one when there are none, and is not offered to other agents', async () => {
    mocks.send.mockResolvedValue({ templates: [] });
    render(menu(vi.fn()));
    expect(await screen.findByText(/No team templates yet/)).toBeInTheDocument();
    cleanup();
    render(menu());
    expect(screen.queryByText('Team')).not.toBeInTheDocument();
    expect(mocks.send).toHaveBeenCalledTimes(1);
  });

  it('shows a chip that removes it, and sends only the id and the name', () => {
    const team = new TeamAttachment({ templateId: 't1', name: 'GIS review' });
    const onRemove = vi.fn();
    render(<AttachmentPreview attachments={[team]} onRemove={onRemove} />);
    expect(screen.getByText('Team: GIS review')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Remove the team GIS review' }));
    expect(onRemove).toHaveBeenCalledWith(team.id);
    expect({ ...team.toPayload() }).toEqual({ type: AttachmentType.Team, id: 't1', name: 'GIS review' });
    // A message handed back for a new chat brings its team along.
    const back = attachmentFromPayload({ type: 'team', id: 't1', name: 'GIS review' });
    expect(back).toBeInstanceOf(TeamAttachment);
    expect((back as TeamAttachment).templateId).toBe('t1');
  });
});
