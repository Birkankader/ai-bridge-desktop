import { useTranslation } from '@/i18n';

/** The exact approved proposal, including the command's shell and working directory. */
export function NativePermissionPreview({ preview }: { preview: unknown }) {
  const { t } = useTranslation('chat');
  const proposal = preview && typeof preview === 'object' ? preview as Record<string, unknown> : {};
  const fileEdit = typeof proposal.before === 'string' && typeof proposal.after === 'string';
  const provider = (proposal.provider && typeof proposal.provider === 'object' ? proposal.provider : {}) as Record<string, unknown>;
  const samplingMessages = Array.isArray(proposal.messages)
    ? proposal.messages as Array<{ role?: unknown; content?: { text?: unknown } }>
    : [];
  return <div className="space-y-2 text-xs">
    {proposal.tool === 'mcp_sampling' && <>
      <p className="break-all font-medium">{t('native.samplingServer', { server: String(proposal.serverName), revision: String(proposal.configRevision) })}</p>
      <p className="text-state-warning-fg">{t('native.samplingWarning')}</p>
      <p className="break-all font-mono">{t('native.samplingProvider', { protocol: String(provider.protocol), endpoint: String(provider.endpoint), model: String(provider.model) })}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · {String(proposal.endpointOrCommand)}</p>
      <p className="break-all">{t('native.samplingContext')} · {t('native.samplingTokens', { count: String(proposal.maxTokens) })}</p>
      {typeof proposal.systemPrompt === 'string' && proposal.systemPrompt !== '' && <details open><summary>{t('native.samplingSystem')}</summary>
        <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{proposal.systemPrompt}</pre>
      </details>}
      <details open><summary>{t('native.samplingMessages')}</summary>
        <div className="space-y-1">{samplingMessages.map((message, index) => <div key={index}>
          <p className="font-mono">{String(message.role)}</p>
          <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{String(message.content?.text ?? '')}</pre>
        </div>)}</div>
      </details>
    </>}
    {proposal.tool === 'mcp' && <>
      <p className="break-all font-medium">{String(proposal.serverName)} · {String(proposal.originalToolName)}</p>
      <p className="text-state-warning-fg">{t('native.mcpEffects')}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · {String(proposal.endpointOrCommand)}{proposal.cwd ? ` · cwd: ${String(proposal.cwd)}` : ''}</p>
      <p className="break-all">{t('native.mcpVersion', { version: String(proposal.protocolVersion), revision: String(proposal.configRevision) })}</p>
      <details open><summary>{t('native.mcpArguments')}</summary><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all">{JSON.stringify(proposal.arguments, null, 2)}</pre></details>
      <details><summary>{t('native.mcpSchema')}</summary><pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all">{JSON.stringify(proposal.inputSchema, null, 2)}</pre></details>
    </>}
    {proposal.tool === 'mcp_resource' && <>
      <p className="break-all font-medium">{String(proposal.serverName)} · {String(proposal.resourceName)}</p>
      <p className="break-all font-mono">{String(proposal.uri)}{proposal.mimeType ? ` · ${String(proposal.mimeType)}` : ''}</p>
      <p className="text-state-warning-fg">{t('native.mcpEffects')}</p>
      <p className="break-all font-mono">{String(proposal.transport)} · {String(proposal.endpointOrCommand)}{proposal.cwd ? ` · cwd: ${String(proposal.cwd)}` : ''}</p>
      <p className="break-all">{t('native.mcpVersion', { version: String(proposal.protocolVersion), revision: String(proposal.configRevision) })}</p>
    </>}
    {fileEdit && <>
      <p className="break-all font-mono">{String(proposal.path ?? '')}</p>
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <div><p>{t('native.before')}</p><pre className="max-h-72 overflow-auto whitespace-pre-wrap rounded border border-border-subtle bg-surface-hover p-2">{String(proposal.before)}</pre></div>
        <div><p>{t('native.after')}</p><pre className="max-h-72 overflow-auto whitespace-pre-wrap rounded border border-border-subtle bg-surface-hover p-2">{String(proposal.after)}</pre></div>
      </div>
    </>}
    <details open={!fileEdit}><summary>{t('native.exactProposal')}</summary>
      <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{JSON.stringify(preview, null, 2)}</pre>
    </details>
  </div>;
}
