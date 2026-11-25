import {ReactNode} from "react";

interface SettingSectionProps {
  /**
   * Omit for a section that opens a screen and so has nothing to distinguish
   * itself from: the screen's own heading already says what it is, and a
   * subtitle repeating it adds a line without adding a distinction.
   */
  title?: ReactNode;
  description?: ReactNode;
  /**
   * Rendered at the far right of the title row. For status that belongs to the
   * section as a whole rather than to any one row — an installed version, an
   * update button — which would otherwise need a row of its own and read as
   * another setting.
   */
  titleAction?: ReactNode;
  /** Beside the title, outside the heading so its name stays the title: who the box applies to. */
  titleBadge?: ReactNode;
  /**
   * Dim the rows and stop them taking input, for a section whose settings
   * cannot take effect yet (a missing dependency, say). The title row stays
   * live so whatever `titleAction` offers — usually the way to fix it — is
   * still reachable.
   */
  disabled?: boolean;
  children: ReactNode;
}

export function SettingSection({
  title,
  description,
  titleAction,
  titleBadge,
  disabled = false,
  children,
}: SettingSectionProps) {
  return (
    <section className="workbench-setting-section mb-8">
      {(title || titleAction) && (
        <div className={`workbench-setting-section-heading flex items-center gap-4 mb-4 ${title ? 'justify-between' : 'justify-end'}`}>
          {title && (titleBadge ? (
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <h2 className="workbench-section-title font-semibold text-text-primary">
                {title}
              </h2>
              {titleBadge}
            </div>
          ) : (
            <h2 className="workbench-section-title font-semibold text-text-primary">
              {title}
            </h2>
          ))}
          {titleAction}
        </div>
      )}
      {description && (typeof description === 'string' ? (
        <p className="text-caption font-normal text-text-tertiary -mt-2 mb-3">{description}</p>
      ) : description)}
      <div
        className={
          'workbench-setting-section-body px-4 ' +
          // aria-disabled rather than a fieldset: the rows are a mix of custom
          // controls and native inputs, and `inert` is not available in every
          // WebView we run in, so pointer-events carries the interaction block
          // while aria-disabled carries the meaning.
          (disabled ? 'opacity-50 pointer-events-none select-none' : '')
        }
        aria-disabled={disabled || undefined}
      >
        {children}
      </div>
    </section>
  );
}
