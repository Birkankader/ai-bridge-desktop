import type { MermaidErrorComponentProps } from 'streamdown';

/**
 * A diagram that cannot be drawn is still what the model wrote: its source stays
 * readable and copyable as a plain code block, and the reason is in the tooltip.
 */
export function MermaidFallback({ chart, error }: MermaidErrorComponentProps) {
  return (
    <pre data-mermaid-fallback title={error} className="my-2 overflow-x-auto rounded-md border border-border-default bg-surface-raised p-3 text-xs">
      <code className="language-mermaid">{chart}</code>
    </pre>
  );
}
