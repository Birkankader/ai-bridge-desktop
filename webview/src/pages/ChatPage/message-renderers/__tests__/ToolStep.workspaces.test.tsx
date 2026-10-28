import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { ContentBlockType, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { ToolStep } from '../ToolStep';
import { ToolWrapper, toolStatus } from '../ToolRenderers/common';
import { buildProjects } from '@/workspaces/projectTags';
import type { ChatWorkspace } from '@/workspaces/types';

vi.mock('@/pages/ChatPage/message-renderers', () => ({ ContextPills: () => null }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => null }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:\\Projects\\ai-bridge' }) }));

const chat = vi.hoisted(() => ({ workspace: null as ChatWorkspace | null }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => chat.workspace }));

afterEach(() => {
  cleanup();
  chat.workspace = null;
});

const AI = 'D:\\Projects\\ai-bridge';
const SITE = 'D:\\Projects\\personel-website';
const workspace = (): ChatWorkspace => ({
  workspace: { id: 'w1', name: 'AI Bridge and site', mainProject: AI, linkedProjects: [SITE], readLinkedClaudeMd: true, createdAt: '', hidden: false },
  projects: buildProjects([AI, SITE]),
});

function call(name: string, input: Record<string, unknown>): ToolUseBlockDto {
  return Object.assign(new ToolUseBlockDto(), { type: ContentBlockType.ToolUse, id: 'toolu_1', name, input });
}

function renderStep(toolUse: ToolUseBlockDto) {
  render(
    <ToolStep toolUse={toolUse} toolResult={undefined} status={toolStatus(undefined, true)}>
      <ToolWrapper><div>detail</div></ToolWrapper>
    </ToolStep>,
  );
  return screen.getByRole('button');
}

describe('ToolStep in a workspace (board 2D)', () => {
  it('tags a step with the project its file is in, and writes the folder relative to that project', () => {
    chat.workspace = workspace();
    const line = renderStep(call('Read', { file_path: `${SITE}\\src\\data\\projects.ts` }));
    expect(line.querySelector('[data-project-tag="personel-website"]')).not.toBeNull();
    expect(line).toHaveTextContent('projects.ts');
    expect(line).toHaveTextContent('src/data');
    expect(line).not.toHaveTextContent('D:');
  });

  it('tags the main project\'s steps with the main project, in the first colour', () => {
    chat.workspace = workspace();
    const line = renderStep(call('Read', { file_path: `${AI}\\gradle.properties` }));
    const tag = line.querySelector('[data-project-tag="ai-bridge"]') as HTMLElement;
    expect(tag).not.toBeNull();
    expect(tag.style.color).toBe('rgb(23, 82, 63)');
  });

  it('tags a command with the project its leading cd goes to, and leaves the cd out of the line', () => {
    chat.workspace = workspace();
    const line = renderStep(call('Bash', { command: `cd "${SITE}" && npm run build` }));
    expect(line.querySelector('[data-project-tag="personel-website"]')).not.toBeNull();
    expect(line).toHaveTextContent('npm run build');
    expect(line).not.toHaveTextContent('cd "');
  });

  it('has no tag for a call that acts on no project', () => {
    chat.workspace = workspace();
    const line = renderStep(call('WebFetch', { url: 'https://example.com/docs' }));
    expect(line.querySelector('[data-project-tag]')).toBeNull();
  });

  it('is exactly the plain step outside a workspace', () => {
    const line = renderStep(call('Read', { file_path: `${AI}\\gradle.properties` }));
    expect(line.querySelector('[data-project-tag]')).toBeNull();
    expect(screen.getByRole('button')).toHaveTextContent('gradle.properties');
  });
});
