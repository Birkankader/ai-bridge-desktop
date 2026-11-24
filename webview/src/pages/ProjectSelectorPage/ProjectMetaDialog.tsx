import { useEffect, useRef, useState } from 'react';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';

interface Props {
  /** The project's real, unedited folder name — shown as context and as the
   * name field's placeholder, so an empty field visibly means "use this". */
  realName: string;
  initialName: string;
  initialDescription: string;
  onConfirm: (name: string, description: string) => void;
  onCancel: () => void;
}

/**
 * Sets a project's display alias and description — a GUI-only overlay (see
 * projectBadge.ts and ProjectRow's displayName prop): neither field is ever
 * written to the real folder or to ~/.claude/projects.
 *
 * Drawn in the page rather than reached for from the platform: a webview has no
 * rename popup of its own.
 */
export function ProjectMetaDialog(props: Props) {
  const { realName, initialName, initialDescription, onConfirm, onCancel } = props;
  const { t } = useTranslation('projectSelector');
  const [name, setName] = useState(initialName);
  const [description, setDescription] = useState(initialDescription);
  const nameRef = useRef<HTMLInputElement>(null);

  // The dialog puts the focus in the name field; its whole text is selected so typing replaces it.
  useEffect(() => {
    nameRef.current?.select();
  }, []);

  const commit = () => onConfirm(name.trim(), description.trim());

  return (
    <Dialog label={t('editDialog.title')} onClose={onCancel} initialFocus={nameRef}
      className="relative flex w-full max-w-md flex-col gap-4 rounded-xl border border-border-default bg-surface-raised p-6 shadow-2xl">
          <div>
            <h2 className="text-md font-semibold text-text-primary">{t('editDialog.title')}</h2>
            <p className="mt-1 truncate text-xs text-text-tertiary">{realName}</p>
          </div>

          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-medium text-text-secondary">
              {t('editDialog.nameLabel')}
            </span>
            <input
              ref={nameRef}
              type="text"
              value={name}
              placeholder={realName}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  commit();
                }
              }}
              className="w-full rounded-lg border border-border-control bg-surface-default px-3 py-2 text-sm text-text-primary outline-none focus:border-accent-primary"
            />
          </label>
          {/* Says what an empty field does, since "falls back to the real
              folder name" is not a thing anyone guesses from an empty box. */}
          <p className="-mt-3 text-xs text-text-tertiary">{t('editDialog.nameHint')}</p>

          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-medium text-text-secondary">
              {t('editDialog.descriptionLabel')}
            </span>
            <textarea
              value={description}
              placeholder={t('editDialog.descriptionPlaceholder')}
              onChange={(e) => setDescription(e.target.value)}
              rows={3}
              className="w-full resize-none rounded-lg border border-border-control bg-surface-default px-3 py-2 text-sm text-text-primary outline-none focus:border-accent-primary"
            />
          </label>

          <div className="flex justify-end gap-2">
            <button
              type="button"
              className="rounded-lg px-4 py-2 text-sm font-medium text-text-secondary transition-colors hover:bg-surface-tooltip hover:text-text-primary"
              onClick={onCancel}
            >
              {t('editDialog.cancel')}
            </button>
            <button
              type="button"
              className="rounded-lg bg-accent-primary-hover px-4 py-2 text-sm font-medium text-text-primary transition-colors hover:bg-accent-primary"
              onClick={commit}
            >
              {t('editDialog.save')}
            </button>
          </div>
    </Dialog>
  );
}
