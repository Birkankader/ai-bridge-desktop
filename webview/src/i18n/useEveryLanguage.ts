import { useEffect, useState } from 'react';
import i18n from './config';
import { SUPPORTED_LOCALES } from './languageMap';

/**
 * Loads the app's languages other than the one on screen, for a search that finds a thing by its name
 * in any of them. True once they are there; until then such a name is English.
 */
export function useEveryLanguage(): boolean {
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    let current = true;
    void i18n.loadLanguages([...SUPPORTED_LOCALES]).then(() => { if (current) setLoaded(true); });
    return () => { current = false; };
  }, []);
  return loaded;
}
