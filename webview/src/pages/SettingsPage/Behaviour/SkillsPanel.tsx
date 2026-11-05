import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeSkill, type NativeSkillList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

/**
 * What a skill's options and bundled files change, one short phrase each. Nothing is listed for a
 * skill with none of them.
 */
function optionNotes(skill: NativeSkill, t: (key: string, options?: Record<string, unknown>) => string): string[] {
  const notes: string[] = [];
  if (skill.modelInvocable === false) notes.push(t('skills.onlyByCommand', { name: skill.name }));
  if (skill.userInvocable === false) notes.push(t('skills.agentOnly'));
  if (skill.argumentHint) notes.push(t('skills.argumentHint', { hint: skill.argumentHint }));
  if (skill.allowedTools?.length) notes.push(t('skills.allowedTools', { tools: skill.allowedTools.join(', ') }));
  if (skill.files) notes.push(t('skills.files', { count: skill.files }));
  return notes;
}

/**
 * The user's installed skills. The prompt lists each enabled skill's name and description, and the
 * model reads one on demand; a skill refines how a task is done and can never grant an approval or
 * add authority. The on/off choice is global only.
 */
export function SkillsPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeSkillList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setList(await send<NativeSkillList>(MessageType.GET_NATIVE_SKILLS, {}));
      setError('');
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const toggle = async (name: string, enabled: boolean) => {
    setBusy(name);
    setError('');
    try {
      setList(await send<NativeSkillList>(MessageType.SET_NATIVE_SKILL_ENABLED, { name, enabled }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  };

  const skills = list?.skills ?? [];
  return (
    <SettingSection title={t('skills.title')} description={t('skills.description')}>
      {list?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {!isConnected ? null : skills.length === 0
        ? <p className="py-2 text-sm text-text-secondary">{t('skills.empty')}</p>
        : <ul className="m-0 list-none divide-y divide-border-default p-0">
          {skills.map(skill => (
            <li key={skill.name} className="flex flex-wrap items-center justify-between gap-2 py-3">
              <div className="min-w-0 flex-1 basis-48">
                <p dir="ltr" className="m-0 break-all font-mono text-sm text-text-primary">{skill.name}</p>
                {skill.bundled && <p className="m-0 text-xs text-text-tertiary">{t('skills.bundled')}</p>}
                {/* Two lines at most, as on the agents list; the whole text is on hover. */}
                {skill.problem
                  ? <p title={t(`skills.problem.${skill.problem}`)} className="m-0 line-clamp-2 break-words text-xs text-state-warning-fg">{t(`skills.problem.${skill.problem}`)}</p>
                  : <p title={skill.description} className="m-0 line-clamp-2 break-words text-xs text-text-secondary">{skill.description}</p>}
                {/* An invocation problem keeps the description, so the user sees which skill it is. */}
                {skill.problem === 'invocation' && skill.description
                  && <p title={skill.description} className="m-0 line-clamp-2 break-words text-xs text-text-secondary">{skill.description}</p>}
                {/* One muted line of notes that wraps; each is two lines at most, whole text on hover. */}
                {!skill.problem && optionNotes(skill, t).length > 0 && (
                  <div className="mt-0.5 flex flex-wrap gap-x-3 gap-y-0.5">
                    {optionNotes(skill, t).map(note => (
                      <p key={note} dir="auto" title={note} className="m-0 line-clamp-2 min-w-0 break-words text-xs text-text-tertiary">{note}</p>
                    ))}
                  </div>
                )}
              </div>
              <ToggleSwitch
                checked={skill.enabled}
                disabled={Boolean(skill.problem) || busy === skill.name}
                ariaLabel={skill.name}
                onChange={enabled => { void toggle(skill.name, enabled); }}
              />
            </li>
          ))}
        </ul>}
    </SettingSection>
  );
}
