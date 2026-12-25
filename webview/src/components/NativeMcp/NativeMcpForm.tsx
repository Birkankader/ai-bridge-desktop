import { useState } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeMcpServer, NativeMcpServerConfig } from '@/shared';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

interface Props {
  server?: NativeMcpServer;
  busy: boolean;
  onSave: (name: string, config: NativeMcpServerConfig, server?: NativeMcpServer) => Promise<boolean>;
  onCancel: () => void;
}

const inputClass = 'mt-1 w-full rounded-md border border-border-control bg-transparent px-2.5 py-1.5 text-body text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
const samples: Record<NativeMcpServerConfig['type'], NativeMcpServerConfig> = {
  http: { type: 'http', url: '', headers: {} },
  sse: { type: 'sse', url: '', headers: {} },
  stdio: { type: 'stdio', command: '', args: [], cwd: '', env: {} },
};

/** Deliberate config submission: saving creates a disabled revision, never launches it. */
export function NativeMcpForm({ server, busy, onSave, onCancel }: Props) {
  const { t } = useTranslation('settings');
  const [name, setName] = useState(server?.name ?? '');
  const [kind, setKind] = useState<NativeMcpServerConfig['type']>(server?.config.type ?? 'http');
  const [json, setJson] = useState(JSON.stringify(server?.config ?? samples.http, null, 2));
  const [error, setError] = useState('');
  // One source of truth for both editors. Preserve headers and optional fields.
  let remote: Extract<NativeMcpServerConfig, { url: string }> | undefined;
  try {
    const parsed = JSON.parse(json);
    if (kind !== 'stdio' && parsed?.type === kind) remote = parsed;
  } catch { /* Keep an incomplete JSON draft untouched until it parses again. */ }
  const submit = async (event: React.FormEvent) => {
    event.preventDefault(); setError('');
    try {
      const config = JSON.parse(json) as NativeMcpServerConfig;
      if (config.type !== kind || !name.trim()) throw new Error(t('nativeMcp.invalidConfig'));
      if (config.type === 'stdio') {
        if (!config.command || !config.cwd || !Array.isArray(config.args) || !config.env) throw new Error(t('nativeMcp.invalidConfig'));
      } else {
        if (typeof config.url !== 'string' || !config.url.trim()) throw new Error(t('mcpSetup.required'));
        if (!config.headers || Object.values(config.headers).some(binding => !binding || typeof binding.environmentVariable !== 'string')) {
          throw new Error(t('nativeMcp.headerReferences'));
        }
      }
      if (await onSave(name.trim(), config, server)) onCancel();
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  return <form onSubmit={event => void submit(event)} className="space-y-3 rounded-lg border border-border-default p-4">
    <label className="block text-sm">{t('nativeMcp.name')}<input autoFocus className={inputClass} value={name} disabled={busy} onChange={event => setName(event.target.value)} /></label>
    <label className="block text-sm">{t('nativeMcp.transport')}<Select className="mt-1 w-full" ariaLabel={t('nativeMcp.transport')} value={kind} disabled={busy} onChange={value => {
      const type = value as NativeMcpServerConfig['type']; setKind(type); setJson(JSON.stringify(samples[type], null, 2));
    }} options={[{ value: 'http', label: 'Streamable HTTP' }, { value: 'sse', label: 'SSE' }, { value: 'stdio', label: 'stdio' }]} /></label>
    {kind !== 'stdio' && (
      <label className="block text-sm">{t('mcpSetup.url')}
        <input type="url" dir="ltr" className={inputClass} placeholder={kind === 'http' ? 'https://example.com/mcp' : 'https://example.com/sse'}
          disabled={busy || !remote} value={typeof remote?.url === 'string' ? remote.url : ''}
          onChange={event => setJson(JSON.stringify({ ...remote, url: event.target.value }, null, 2))} />
      </label>
    )}
    <details key={kind} open={kind === 'stdio'} className="space-y-2">
      <summary className="cursor-pointer text-sm text-text-link">{t('mcpSetup.advanced')}</summary>
      <label className="block text-sm">{t('nativeMcp.publicConfig')}<textarea className={`${inputClass} min-h-56 font-mono`} value={json} spellCheck={false} disabled={busy} onChange={event => setJson(event.target.value)} /></label>
      <p className="text-xs text-text-secondary">{t('nativeMcp.headerReferences')}</p>
      <pre className="overflow-auto whitespace-pre-wrap break-all text-xs">{'"headers": { "Authorization": { "environmentVariable": "MCP_TOKEN", "prefix": "Bearer " } }'}</pre>
      {kind === 'stdio' && <><p className="text-xs text-text-secondary">{t('nativeMcp.stdioConfig')}</p>
        <pre className="overflow-auto whitespace-pre-wrap break-all text-xs">{'"env": { "TOKEN": { "source": "environment", "environmentVariable": "MCP_TOKEN" } }'}</pre></>}
    </details>
    <p className="text-xs text-text-secondary">{t('nativeMcp.saveInert')}</p>
    {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
    <div className="flex gap-2"><Button variant="line" size="lg" type="submit" disabled={busy}>{t('nativeMcp.save')}</Button>
      <Button variant="quiet" size="lg" disabled={busy} onClick={onCancel}>{t('nativeMcp.cancel')}</Button></div>
  </form>;
}
