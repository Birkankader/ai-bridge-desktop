import type { DiagramPlugin } from 'streamdown';

type Mermaid = (typeof import('mermaid'))['default'];
type Config = Parameters<DiagramPlugin['getMermaid']>[0];

/**
 * Mermaid fences as diagrams. Mermaid is a large module, so it is fetched the first
 * time a finished reply holds a diagram on screen, never during the app's startup. A
 * failed fetch is not cached, so the next diagram can try again.
 */
let loader: Promise<Mermaid> | null = null;
function loadMermaid(): Promise<Mermaid> {
  loader ??= import('mermaid').then(module => module.default).catch((error: unknown) => {
    loader = null;
    throw error;
  });
  return loader;
}

function isDark(): boolean {
  const root = document.documentElement;
  return root.classList.contains('dark') || root.dataset.theme === 'dark';
}

/** Mermaid keeps one global configuration, so each render says its own. */
function renderOptions(config: Config) {
  return {
    theme: isDark() ? 'dark' as const : 'default' as const,
    ...config,
    startOnLoad: false,
    // The source is what a model wrote and the result goes into the page. `strict` encodes
    // tags in labels and turns click handlers off, whatever a diagram's own directive asks.
    securityLevel: 'strict' as const,
    secure: ['securityLevel', 'startOnLoad', 'maxTextSize', 'suppressErrorRendering', 'secure'],
    // A failure belongs to the fallback; left on, Mermaid draws its error bomb into <body>.
    suppressErrorRendering: true,
  };
}

export const mermaid: DiagramPlugin = {
  name: 'mermaid',
  type: 'diagram',
  language: 'mermaid',
  getMermaid(config) {
    return {
      initialize() {
        // Configured on each render below: the module may not be here yet.
      },
      async render(id, source) {
        const library = await loadMermaid();
        library.initialize(renderOptions(config));
        const { svg } = await library.render(id, source);
        return { svg };
      },
    };
  },
};
