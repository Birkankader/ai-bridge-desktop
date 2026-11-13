/**
 * The class names the board's own controls share, so a button or a field looks the same on the
 * page and in every dialog of it. Their rules are in `styles/board.css`.
 */

/** The main action of where it stands. `bg-accent-primary` is what gives it the app's gradient. */
export const BTN_PRIMARY = 'board-btn bg-accent-primary text-accent-primary-fg hover:bg-accent-primary-hover';
/** An action beside the main one: a line around it. */
export const BTN_LINE = 'board-btn board-btn--line';
/** An action that can wait: words alone until the pointer comes. */
export const BTN_QUIET = 'board-btn board-btn--quiet';
/** A button that is only an icon. It needs an `aria-label`. */
export const BTN_ICON = 'board-icon-btn';
/** A text field or a select's trigger on a raised surface. */
export const FIELD = 'board-field';
