import { useState } from 'react';
import { ArrowPathIcon, BoltIcon, EyeIcon, EyeSlashIcon, KeyIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';
import { useUserEnvironment } from './useUserEnvironment';

export function UserEnvironment() {
  const { t } = useTranslation('settings');
  const env = useUserEnvironment();
  const [revealed, setRevealed] = useState(false);
  const disabled = env.loading || !env.supported || env.loadError;
  return (
    <SettingSection
      title={<span className="flex items-center gap-2"><KeyIcon className="w-5 h-5 text-accent-primary" />{t('connection.title')}</span>}
      description={t('connection.description')}
      titleAction={<span className="text-xs text-text-tertiary whitespace-nowrap">{t('connection.windowsUserEnv')}</span>}
    >
      <div className="py-4 space-y-4">
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {env.keys.map(key => {
            const token = key === 'ANTHROPIC_AUTH_TOKEN';
            const label = token && revealed ? t('connection.hideToken') : t('connection.showToken');
            return <div key={key} className={token ? 'md:col-span-2 min-w-0' : 'min-w-0'}>
              <label htmlFor={key} className="block mb-2 text-xs font-mono text-text-secondary break-all">{key}</label>
              <div className="relative">
                <input id={key} name={key} type={token && !revealed ? 'password' : 'text'}
                  value={env.values[key]} onChange={event => env.change(key, event.target.value)} onBlur={() => env.save(key)}
                  disabled={disabled} autoComplete="off" spellCheck={false} autoCapitalize="none"
                  placeholder={token ? '' : key === 'ANTHROPIC_BASE_URL' ? 'https://api.example.com' : 'claude-sonnet-4-6'}
                  className={`w-full min-w-0 rounded border border-border-default bg-surface-hover text-text-primary text-sm px-3 py-2.5 outline-none focus:border-accent-primary disabled:opacity-45 ${token ? 'pr-11' : ''}`}
                />
                {token && <button type="button" disabled={disabled} aria-label={label} title={label} aria-pressed={revealed}
                  onMouseDown={event => event.preventDefault()} onClick={() => setRevealed(value => !value)}
                  className="absolute right-1 top-1/2 -translate-y-1/2 w-9 h-9 flex items-center justify-center rounded text-text-tertiary hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent-primary disabled:opacity-45">
                  {revealed ? <EyeIcon className="w-4 h-4" /> : <EyeSlashIcon className="w-4 h-4" />}
                </button>}
              </div>
            </div>;
          })}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-xs text-text-tertiary flex-1 min-w-[180px]" role="status">
            {env.loading ? t('connection.loading') : env.loadError ? t('connection.loadError') : !env.supported ? t('connection.windowsOnly')
              : env.saveState === 'error' ? t('connection.saveError') : env.saveState === 'saving' ? t('connection.saving')
              : env.saveState === 'saved' ? t('connection.saved') : t('connection.autoSave')}
          </p>
          <button type="button" disabled={disabled || env.testing} onClick={() => void env.test()}
            className="inline-flex items-center justify-center gap-2 rounded px-3 py-2 text-sm font-medium bg-accent-primary text-[var(--accent-primary-fg)] hover:opacity-90 disabled:opacity-45 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-primary">
            {env.testing ? <ArrowPathIcon className="w-4 h-4 animate-spin" /> : <BoltIcon className="w-4 h-4" />}
            {env.testing ? t('connection.testing') : 'Test Connection'}
          </button>
        </div>
        {env.result && <p role="status" className={`text-sm rounded border px-3 py-2 ${env.result.code === 'connected' ? 'text-state-success-fg border-state-success-border bg-state-success-bg' : 'text-state-error-fg border-state-error-border bg-state-error-bg'}`}>
          {t(`connection.result.${env.result.code}`)}{env.result.httpStatus ? ` (HTTP ${env.result.httpStatus})` : ''}
        </p>}
      </div>
    </SettingSection>
  );
}
