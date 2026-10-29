import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { NativePermissionPreview } from '../PermissionBanner/NativePermissionPreview';
import { i18n } from '@/i18n';

afterEach(cleanup);

describe('native MCP resource permission preview', () => {
  it('names the exact server and resource with the shared effects warning', () => {
    render(
      <NativePermissionPreview
        preview={{
          tool: 'mcp_resource',
          serverName: 'Fixture',
          resourceName: 'Alpha',
          uri: 'fixture://a',
          mimeType: 'text/plain',
          transport: 'http',
          endpointOrCommand: 'http://127.0.0.1:9/mcp',
          protocolVersion: '2025-11-25',
          configRevision: 'rev-1',
          catalogueRevision: 'cat-1',
        }}
      />,
    );
    expect(screen.getByText('Fixture · Alpha')).toBeVisible();
    expect(screen.getByText('fixture://a · text/plain')).toBeVisible();
    expect(screen.getByText(i18n.t('native.mcpEffects', { ns: 'chat' }))).toBeVisible();
    expect(screen.getAllByText(/2025-11-25/).length).toBeGreaterThan(0);
  });
  it('shows the exact sampling prompt, target provider, context rule and billing warning', () => {
    render(
      <NativePermissionPreview
        preview={{
          tool: 'mcp_sampling',
          serverName: 'Fixture',
          configRevision: 'rev-1',
          transport: 'stdio',
          endpointOrCommand: 'node server.js',
          provider: { protocol: 'openai_chat_completions', endpoint: 'http://127.0.0.1:9/v1', model: 'company/model' },
          messages: [{ role: 'user', content: { type: 'text', text: 'Pick a word' } }],
          systemPrompt: 'Be terse.',
          includeContext: 'none',
          maxTokens: 4096,
        }}
      />,
    );
    expect(screen.getByText(/Server-initiated sampling · Fixture · configuration rev-1/)).toBeVisible();
    expect(screen.getByText(i18n.t('native.samplingWarning', { ns: 'chat' }))).toBeVisible();
    expect(screen.getAllByText(/company\/model/).length).toBeGreaterThan(0);
    expect(screen.getByText('Be terse.')).toBeVisible();
    expect(screen.getByText('Pick a word')).toBeVisible();
    expect(screen.getAllByText(/4096/).length).toBeGreaterThan(0);
  });
});
