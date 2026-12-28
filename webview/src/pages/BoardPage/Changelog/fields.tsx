import { useId, type ReactNode } from 'react';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import { CHANGELOG_LANGUAGES, type ChangelogLanguage } from '@/shared';
import { FIELD } from '../boardLook';

/** A field with its name over it and, when it needs one, a line under it. */
export function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="min-w-0 space-y-1.5">
      <label htmlFor={id} className="board-label block">{label}</label>
      {children(id)}
      {hint && <p className="board-hint">{hint}</p>}
    </div>
  );
}

/** The branch releases come from. One that is gone from the repository is still named. */
export function BranchField({ branches, value, onChange }: { branches: string[]; value: string; onChange: (branch: string) => void }) {
  const { t } = useTranslation('changelog');
  const offered = value && !branches.includes(value) ? [value, ...branches] : branches;
  return (
    <Field label={t('fields.branch')} hint={t('fields.branchHint')}>
      {id => (
        <Select
          id={id}
          value={value}
          options={offered.map(branch => ({ value: branch, label: branch }))}
          onChange={onChange}
          ariaLabel={t('fields.branch')}
          dir="ltr"
          className="w-full"
        />
      )}
    </Field>
  );
}

export function LanguageField({ value, onChange }: { value: ChangelogLanguage; onChange: (language: ChangelogLanguage) => void }) {
  const { t } = useTranslation('changelog');
  return (
    <Field label={t('fields.language')} hint={t('fields.languageHint')}>
      {id => (
        <Select
          id={id}
          value={value}
          options={CHANGELOG_LANGUAGES.map(language => ({ value: language, label: t(`languages.${language}`) }))}
          onChange={next => onChange(CHANGELOG_LANGUAGES.find(language => language === next) ?? value)}
          ariaLabel={t('fields.language')}
          className="w-full"
        />
      )}
    </Field>
  );
}

/** The address of the Confluence page each release's page goes under. */
export function ParentField({ value, onChange, hint }: { value: string; onChange: (address: string) => void; hint?: ReactNode }) {
  const { t } = useTranslation('changelog');
  return (
    <Field label={t('fields.parent')} hint={hint ?? t('fields.parentHint')}>
      {id => (
        <input
          id={id}
          type="url"
          value={value}
          onChange={event => onChange(event.target.value)}
          placeholder="https://confluence.example.com/display/PRJ/Changelog"
          className={FIELD}
          data-code=""
          dir="ltr"
          spellCheck={false}
        />
      )}
    </Field>
  );
}
