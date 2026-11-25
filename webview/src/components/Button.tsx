import { forwardRef, type ButtonHTMLAttributes } from 'react';

/**
 * How much a button asks for:
 * - `primary`: the main action of where it stands, filled with the accent (one per place);
 * - `line`: an action beside the main one, with a line around it;
 * - `quiet`: an action that can wait, such as Cancel, words alone until the pointer comes;
 * - `danger`: an action that cannot be undone, filled with the error colour.
 */
export type ButtonVariant = 'primary' | 'line' | 'quiet' | 'danger';

/** `sm` 24px beside small text, `md` 28px, `lg` 32px for a dialog's or a page's own actions. */
export type ButtonSize = 'sm' | 'md' | 'lg';

const VARIANT_CLASS: Record<ButtonVariant, string> = {
  // `bg-accent-primary` is what gives a button the app's gradient (`styles/atmosphere.css`).
  primary: 'app-button bg-accent-primary text-accent-primary-fg hover:bg-accent-primary-hover',
  line: 'app-button app-button--line',
  quiet: 'app-button app-button--quiet',
  danger: 'app-button app-button--danger',
};

/**
 * The class of a button of [variant], for an element that is not a `<button>` but must look like
 * one (a link, a file input's label). Its size is the `data-size` attribute, as on `Button`.
 */
export function buttonClass(variant: ButtonVariant): string {
  return VARIANT_CLASS[variant];
}

/** A button that is only an icon, 28px square. It needs an `aria-label` or a `title`. */
export const ICON_BUTTON_CLASS = 'app-icon-button';

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** Fully rounded, for a button that stands among chips. */
  shape?: 'pill';
}

/**
 * The app's one button: every action with words on it is drawn by this, so a dialog's, a
 * page's and a panel's buttons have the same heights, corners, type and weights. Its look is
 * in `styles/atmosphere.css`. `className` is for where it sits (margins, width), not for its look.
 * It is `type="button"` unless told otherwise, so it never submits a form by accident.
 */
export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = 'line', size = 'md', shape, type = 'button', className, ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={className ? `${VARIANT_CLASS[variant]} ${className}` : VARIANT_CLASS[variant]}
      data-size={size === 'md' ? undefined : size}
      data-shape={shape}
      {...rest}
    />
  );
});
