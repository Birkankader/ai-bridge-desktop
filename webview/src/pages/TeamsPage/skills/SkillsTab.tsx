import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import type { SkillsLocationState } from '@/hooks/useTeamsNavigation';
import { useTranslation } from '@/i18n';
import { Route, parseSkillNameFromPath, routeToPath, skillToPath, withWorkingDir } from '@/router/routes';
import {
  MessageType,
  parseFieldError,
  type NativeSkill,
  type NativeSkillDeleted,
  type NativeSkillDetail,
  type NativeSkillImported,
} from '@/shared';
import { duplicateSkill } from './duplicateSkill';
import { SkillEditor } from './SkillEditor';
import { NEW_SKILL_KEY, handOverSkill } from './skillMemory';
import { skillDeleteQuestion } from './skillQuestions';
import { SkillsList } from './SkillsList';
import { useSkills } from './useSkills';

const messageOf = (caught: unknown) => parseFieldError(caught instanceof Error ? caught.message : String(caught)).message;

/**
 * The Skills tab: every skill the core lists (the user's folders, the plugins' and the app's) with
 * New skill and Import skill folder, and at `skills/<name>` one skill's editor; `skills` with
 * `{newSkill: true}` in the location's state is a new skill's editor (any word can be a skill's
 * name, so a path cannot say "new").
 */
export function SkillsTab() {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const location = useLocation();
  const name = parseSkillNameFromPath(location.pathname);
  const creating = name === null && (location.state as SkillsLocationState | null)?.newSkill === true;
  const skills = useSkills();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const { list, error, isConnected, send } = skills;
  const names = list?.skills.map(skill => skill.name) ?? [];

  const toList = () => navigate(withWorkingDir(routeToPath(Route.SKILLS)));
  const open = (skill: string, options?: { replace?: boolean }) => navigate(withWorkingDir(skillToPath(skill)), options);
  const create = () => navigate(withWorkingDir(routeToPath(Route.SKILLS)), { state: { newSkill: true } satisfies SkillsLocationState });

  /** One action of the list: one at a time, and what it refused is shown above the list. */
  const act = async (task: () => Promise<void>) => {
    setBusy(true);
    skills.setError('');
    setNotice('');
    try {
      await task();
    } catch (caught) {
      skills.setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  };

  // A Claude Code skill folder, for example: copied in under its own name, then opened, saying what it left out.
  const importFolder = () => act(async () => {
    const answer = await send<NativeSkillImported>(MessageType.IMPORT_NATIVE_SKILL, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    if (answer.status !== 'ok') return;
    skills.apply(answer.skills);
    const left = answer.skipped.map(item => `${item.path} (${t(`skills.importSkip.${item.reason}`)})`);
    const note = left.length > 0
      ? `${t('skills.imported')} ${t('skills.importLeft', { count: left.length, files: left.join(', ') })}`
      : t('skills.imported');
    handOverSkill(answer.skill, note);
    open(answer.skill.name);
  });

  // A copy is saved at once under a free name and shows up on the list, as an agent's copy does.
  const duplicate = (skill: NativeSkill) => act(async () => {
    const detail = await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: skill.name });
    const copy = await duplicateSkill(send, detail, names, t('skills.copyUnavailable'));
    skills.apply(copy.saved.skills);
    if (copy.left.length > 0) {
      setNotice(t('skills.copyLeft', { name: copy.saved.skill.name, count: copy.left.length, files: copy.left.join(', ') }));
    }
  });

  // The question lists the files that go with it, so the skill is read first.
  const remove = (skill: NativeSkill) => act(async () => {
    const detail = await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: skill.name });
    if (!(await confirm(skillDeleteQuestion(t, detail)))) return;
    const answer = await send<NativeSkillDeleted>(MessageType.DELETE_NATIVE_SKILL, {
      name: skill.name,
      ...(detail.sha256 ? { baseDigest: detail.sha256 } : {}),
    });
    skills.apply(answer.skills);
  });

  let body;
  if (!isConnected || !list) {
    body = error ? null : <p role="status" className="m-0 text-sm text-text-secondary">{t('skills.loading')}</p>;
  } else if (name !== null || creating) {
    // Keyed by its skill, so another skill (or a new one) is a fresh editor with its own draft.
    body = <SkillEditor key={name ?? NEW_SKILL_KEY} name={name} skills={skills} onBack={toList} onOpen={open} />;
  } else {
    body = (
      <SkillsList
        skills={list.skills}
        budget={list.budget}
        toggling={skills.toggling}
        busy={busy}
        onCreate={create}
        onImport={() => { void importFolder(); }}
        onToggle={(skill, enabled) => { void skills.setEnabled(skill.name, enabled); }}
        onEdit={(skill) => open(skill.name)}
        onDuplicate={(skill) => { void duplicate(skill); }}
        onDelete={(skill) => { void remove(skill); }}
      />
    );
  }

  return (
    <>
      {list?.notice && <p role="status" className="m-0 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="status" data-skills-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {notice && name === null && <p role="status" data-skills-notice className="m-0 text-sm text-state-warning-fg">{notice}</p>}
      {body}
      {confirmDialog}
    </>
  );
}
