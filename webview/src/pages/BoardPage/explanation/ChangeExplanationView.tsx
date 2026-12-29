import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Select } from '@/components/Select';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type GitBranchesAnswer, type GitChangesScope } from '@/shared';
import { ExplanationReader } from './ExplanationReader';
import { useChangesExplanation, useChangesExplanationActions, useChangesStillExplained } from './useExplanations';

/** File names said in one line; the rest are counted. */
const NAMED = 5;

/**
 * The explanation of a development that has no pull request: what the branch the folder is on holds
 * that the one it left does not, or only what is not committed.
 */
export function ChangeExplanationView({ folder, onClose }: { folder: string; onClose: () => void }) {
  const { t } = useTranslation('explanation');
  const { send, isConnected } = useBridge();
  const query = useChangesExplanation(folder);
  const view = query.data?.explanation;
  const written = view?.explanation ?? null;
  const running = view?.state === 'explaining';
  const { data: branches } = useQuery({
    queryKey: [MessageType.GET_GIT_BRANCHES, folder],
    enabled: isConnected && !running,
    retry: false,
    refetchOnMount: 'always',
    queryFn: async () => await send<GitBranchesAnswer>(MessageType.GET_GIT_BRANCHES, { workingDir: folder }),
  });
  const [picked, setPicked] = useState<{ scope?: GitChangesScope; base?: string }>({});
  const bases = (branches?.branches ?? []).filter(name => name !== branches?.current);
  const scope = picked.scope ?? written?.scope ?? 'branch';
  const base = [picked.base, written?.to, branches?.base].find(name => name && bases.includes(name)) ?? null;
  const actions = useChangesExplanationActions(folder, scope, base);
  const current = useChangesStillExplained(folder, running ? undefined : written?.explainedAt);

  const branch = written?.title ?? query.data?.branch ?? '';
  const place = query.data?.folder ?? '';
  const namesOf = (files: readonly string[]) => {
    const named = files.slice(0, NAMED).join(', ');
    return files.length > NAMED ? t('change.andMore', { files: named, count: files.length - NAMED }) : named;
  };
  return (
    <ExplanationReader
      explained={{
        kind: 'change',
        key: `change:${view?.key ?? folder}`,
        label: t('change.label', { branch }),
        title: branch,
        name: written?.to ? `${place} · ${branch} → ${written.to}` : `${place} · ${branch}`,
        url: null,
        fileName: `${place}-${branch}`.replace(/[^\p{L}\p{N}._-]+/gu, '-'),
        stale: !running && written !== null && !current,
        view,
        loading: query.isLoading,
        error: query.error,
        actions,
        options: (
          <div className="explain-start__scope">
            <label>
              <span>{t('change.scope.label')}</span>
              <Select
                ariaLabel={t('change.scope.label')}
                value={scope}
                onChange={value => setPicked(known => ({ ...known, scope: value as GitChangesScope }))}
                options={(['branch', 'uncommitted'] as const).map(value => ({ value, label: t(`change.scope.${value}`) }))}
              />
            </label>
            {scope === 'branch' && base && (
              <label>
                <span>{t('change.scope.base')}</span>
                <Select
                  ariaLabel={t('change.scope.base')}
                  value={base}
                  onChange={value => setPicked(known => ({ ...known, base: value }))}
                  options={bases.map(name => ({ value: name, label: name }))}
                />
              </label>
            )}
            <p className="explain-hint">{t(scope === 'branch' ? 'change.scope.branchHint' : 'change.scope.uncommittedHint')}</p>
          </div>
        ),
        notices: [
          ...(written?.scope === 'uncommitted' ? [t('change.onlyUncommitted')] : []),
          ...(written?.withheld?.length ? [t('change.withheld', { files: namesOf(written.withheld) })] : []),
          ...(written?.tooLarge?.length ? [t('change.tooLarge', { files: namesOf(written.tooLarge) })] : []),
          ...(written?.partly ? [t('change.partly')] : []),
        ],
      }}
      onClose={onClose}
    />
  );
}
