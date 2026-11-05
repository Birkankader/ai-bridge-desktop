import { memo, useMemo } from 'react';
import { Streamdown } from 'streamdown';
import { math } from '@/utils/mathPlugin';
import { code, streamingCode } from '@/utils/codePlugin';
import { mermaid } from '@/utils/mermaidPlugin';
import { MermaidFallback } from './MermaidFallback';
import { MARKDOWN_COMPONENTS } from '../message-renderers/components/MarkdownFileLink';
import { prepareAssistantMarkdown } from '../message-renderers/utils/markdownFileLink';
import { linkCitations } from '../citations/citations';
import { useMessageActivity } from './MessageActivityContext';
import { usePageActivity } from './usePageActivity';

// No download control on a diagram: it would go through a browser download link rather
// than the OS save dialog the app uses. Copy gives the source.
const controls = { code: true, table: true, mermaid: { copy: true, download: false, fullscreen: true, panZoom: true } };
const plugins = { math, code, mermaid };
// While a reply streams a fence is half a diagram: it stays a code block until it is done.
const streamingPlugins = { math, code: streamingCode };
const mermaidOptions = { errorComponent: MermaidFallback };

/** Context/status changes around a message must not reparse its unchanged Markdown. */
export const MessageMarkdown = memo(function MessageMarkdown(props: {
  content: string;
  isStreaming: boolean;
  workingDirectory: string | null;
}) {
  const { content, isStreaming, workingDirectory } = props;
  const messageActive = useMessageActivity();
  const pageActive = usePageActivity();
  // Web search anchors first, so the file-link pass sees ordinary `#cite-` links.
  const markdown = useMemo(
    () => prepareAssistantMarkdown(linkCitations(content, isStreaming), workingDirectory),
    [content, isStreaming, workingDirectory],
  );
  return (
    <Streamdown mode={isStreaming ? 'streaming' : 'static'} parseIncompleteMarkdown={isStreaming}
      isAnimating={isStreaming && messageActive && pageActive} components={MARKDOWN_COMPONENTS}
      controls={controls} plugins={isStreaming ? streamingPlugins : plugins} mermaid={mermaidOptions}>
      {markdown}
    </Streamdown>
  );
});
