import { useState } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeMcpServer, NativeMcpServerConfig } from '@/shared';

interface Props {
  server?: NativeMcpServer;
  busy: boolean;
  onSave: (name: string, config: NativeMcpServerConfig, server?: NativeMcpServer) => Promise<boolean>;
  onCancel: () => void;
}

const inputClass = 'w-full rounded border border-border-default bg-surface-base p-2 text-sm';
const samples: Record<NativeMcpServerConfig['type'], NativeMcpServerConfig> = {
  http: { type: 'http', url: 'https://example.com/mcp', headers: {} },
  sse: { type: 'sse', url: 'https://example.com/sse', headers: {} },
  stdio: { type: 'stdio', command: '', args: [], cwd: '', env: {} },
};

/** Deliberate config submission: saving creates a disabled revision, never launches it. */
export function NativeMcpForm({ server, busy, onSave, onCancel }: Props) {
  const { t } = useTranslation('settings');
  const [name, setName] = useState(server?.name ?? '');
  const [kind, setKind] = useState<NativeMcpServerConfig['type']>(server?.config.type ?? 'http');
  const [json, setJson] = useState(JSON.stringify(server?.config ?? samples.http, null, 2));
  const [error, setError] = useState('');
  const submit = async (event: React.FormEvent) => {
    event.preventDefault(); setError('');
    try {
      const config = JSON.parse(json) as NativeMcpServerConfig;
      if (config.type !== kind || !name.trim()) throw new Error(t('nativeMcp.invalidConfig'));
      if (config.type === 'stdio') {
        if (!config.command || !config.cwd || !Array.isArray(config.args) || !config.env) throw new Error(t('nativeMcp.invalidConfig'));
      } else {
        if (!config.url || !config.headers || Object.values(config.headers).some(binding => !binding || typeof binding.environmentVariable !== 'string')) {
          throw new Error(t('nativeMcp.headerReferences'));
        }
      }
      if (await onSave(name.trim(), config, server)) onCancel();
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  return <form onSubmit={event => void submit(event)} className="space-y-3 rounded border border-border-default p-3">
    <label className="block text-sm">{t('nativeMcp.name')}<input className={inputClass} value={name} disabled={busy} onChange={event => setName(event.target.value)} /></label>
    <label className="block text-sm">{t('nativeMcp.transport')}<select className={inputClass} value={kind} disabled={busy} onChange={event => {
      const type = event.target.value as NativeMcpServerConfig['type']; setKind(type); setJson(JSON.stringify(samples[type], null, 2));
    }}><option value="http">Streamable HTTP</option><option value="sse">SSE</option><option value="stdio">stdio</option></select></label>
    <label className="block text-sm">{t('nativeMcp.publicConfig')}<textarea className={`${inputClass} min-h-56 font-mono`} value={json} spellCheck={false} disabled={busy} onChange={event => setJson(event.target.value)} /></label>
    <p className="text-xs text-text-secondary">{t('nativeMcp.headerReferences')}</p>
    <pre className="overflow-auto whitespace-pre-wrap break-all text-xs">{'"headers": { "Authorization": { "environmentVariable": "MCP_TOKEN", "prefix": "Bearer " } }'}</pre>
    {kind === 'stdio' && <><p className="text-xs text-text-secondary">{t('nativeMcp.stdioConfig')}</p>
      <pre className="overflow-auto whitespace-pre-wrap break-all text-xs">{'"env": { "TOKEN": { "source": "environment", "environmentVariable": "MCP_TOKEN" } }'}</pre></>}
    <p className="text-xs text-text-secondary">{t('nativeMcp.saveInert')}</p>
    {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
    <div className="flex gap-2"><button type="submit" disabled={busy} className="rounded border border-border-default px-3 py-2 text-sm disabled:opacity-50">{t('nativeMcp.save')}</button>
      <button type="button" disabled={busy} className="px-3 py-2 text-sm" onClick={onCancel}>{t('nativeMcp.cancel')}</button></div>
  </form>;
}
