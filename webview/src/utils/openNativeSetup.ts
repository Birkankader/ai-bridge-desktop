/**
 * Opens the setup of the built-in agent (endpoint, key, model) in a dialog over this window.
 *
 * Hook-free like {@link openGuide}: its callers (the first screen, the Guide) need no context of
 * their own, so the request is a window event that the one `NativeSetupHost` in the app answers.
 */

/** Window event asking the app to show the setup dialog. */
export const OPEN_NATIVE_SETUP_EVENT = 'open-native-setup';

/** Window event the app sends once the setup dialog has closed, finished or skipped. */
export const NATIVE_SETUP_CLOSED_EVENT = 'native-setup-closed';

export function openNativeSetup(): void {
  window.dispatchEvent(new CustomEvent(OPEN_NATIVE_SETUP_EVENT));
}
