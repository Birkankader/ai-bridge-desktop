import { useRef, type MouseEvent } from 'react';

/**
 * Handlers for the button of a list that closes itself on any press outside it, this button included: a
 * press that found the list open has closed it by the time of the click, which must not open it again.
 */
export function useOpenerPress(isOpen: boolean, onPress: () => void) {
  const wasOpen = useRef(false);
  return {
    onMouseDown: (event: MouseEvent) => {
      // The keyboard stays where it is: a list that closes hands it on itself.
      event.preventDefault();
      wasOpen.current = isOpen;
    },
    onClick: () => {
      const closedIt = wasOpen.current;
      wasOpen.current = false;
      if (!closedIt) onPress();
    },
  };
}
