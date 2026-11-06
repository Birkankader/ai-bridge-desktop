import { useTranslation } from '@/i18n';
import type { NativeSkillFile } from '@/shared';
import { ARGUMENTS, sizeOf, type SkillForm } from './skillRules';

const pre = 'm-0 max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-sunken p-2 text-start font-mono text-xs text-text-primary';

/**
 * What the skill on screen gives, from the fields as they are now (saved or not): what the agent is
 * offered and gets when it opens the skill with `read_skill`, and the message `/name` sends with
 * what the user types after it. Kept to what the fields decide; the core composes the real text.
 */
export function SkillPreview({ form, files }: { form: SkillForm; files: NativeSkillFile[] }) {
  const { t } = useTranslation('teams');
  const name = form.name.trim() || '…';
  const typed = t('skills.preview.typed', { name });
  const instructions = form.instructions.trim();
  const sent = `${instructions.split(ARGUMENTS).join(typed)}\n\n## The task\n\n${typed}`;

  return (
    <details data-skill-preview className="rounded-[10px] border border-border-subtle p-2.5">
      <summary className="cursor-pointer text-sm font-medium text-text-primary">{t('skills.preview.title')}</summary>
      <div className="mt-2 space-y-3">
        <section data-preview-agent className="space-y-1.5">
          <h4 className="m-0 text-xs font-semibold text-text-primary">{t('skills.preview.agentTitle')}</h4>
          {form.modelInvocable
            ? (
              <>
                <p className="m-0 text-xs text-text-secondary">{t('skills.preview.listed')}</p>
                <p dir="auto" className={pre}><span dir="ltr">{name}</span>{': '}{form.description.trim() || t('skills.preview.noDescription')}</p>
              </>
            )
            : <p className="m-0 text-xs text-text-secondary">{t('skills.preview.notListed', { name })}</p>}
          <p className="m-0 text-xs text-text-secondary">{t('skills.preview.readSkill')}</p>
          <pre dir="auto" className={pre}>{instructions || t('skills.preview.noInstructions')}</pre>
          {files.length === 0
            ? <p className="m-0 text-xs text-text-secondary">{t('skills.preview.noFiles')}</p>
            : (
              <ul className="m-0 list-none space-y-0.5 p-0">
                {files.map(file => (
                  <li key={file.path} className="flex flex-wrap gap-x-2 text-xs">
                    <span dir="ltr" className="break-all font-mono text-text-primary">{file.path}</span>
                    <span className="text-text-tertiary">{t('skills.ownFiles.size', { size: sizeOf(file.bytes) })}</span>
                  </li>
                ))}
              </ul>
            )}
          {form.allowedTools.length > 0 && (
            <p className="m-0 text-xs text-text-secondary">
              {t('skills.preview.allowedTools')}{' '}
              <span dir="ltr" className="font-mono">{form.allowedTools.join(', ')}</span>
            </p>
          )}
        </section>
        <section data-preview-command className="space-y-1.5">
          <h4 className="m-0 text-xs font-semibold text-text-primary">
            {/* Set apart, so a right-to-left sentence keeps the / in front of the name. */}
            {t('skills.preview.commandTitle', { command: `⁨/${name}⁩` })}
          </h4>
          {form.userInvocable
            ? (
              <>
                <p className="m-0 text-xs text-text-secondary">{t('skills.preview.commandSends')}</p>
                <pre dir="auto" className={pre}>{sent}</pre>
              </>
            )
            : <p className="m-0 text-xs text-text-secondary">{t('skills.preview.noCommand')}</p>}
        </section>
      </div>
    </details>
  );
}
