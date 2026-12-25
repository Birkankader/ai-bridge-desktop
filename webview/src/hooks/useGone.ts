import { useEffect, useRef, type RefObject } from 'react';

/**
 * Whether the component is gone. What a dialog was waiting for when the person closed it must open
 * nothing and take them nowhere: they closed it to stop that.
 */
export function useGone(): RefObject<boolean> {
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => { gone.current = true; };
  }, []);
  return gone;
}
