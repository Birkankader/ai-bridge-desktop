import { memo, useMemo } from 'react';
import { Streamdown } from 'streamdown';
import { math } from '@/utils/mathPlugin';
import { code, streamingCode } from '@/utils/codePlugin';
import { MARKDOWN_COMPONENTS } from '../message-renderers/components/MarkdownFileLink';
import { prepareAssistantMarkdown } from '../message-renderers/utils/markdownFileLink';
import { useMessageActivity } from './MessageActivityContext';
import { usePageActivity } from './usePageActivity';

const controls = { code: true, table: true };
const plugins = { math, code };
const streamingPlugins = { math, code: streamingCode };

/** Context/status changes around a message must not reparse its unchanged Markdown. */
export const MessageMarkdown = memo(function MessageMarkdown(props: {
  content: string;
  isStreaming: boolean;
  workingDirectory: string | null;
}) {
  const { content, isStreaming, workingDirectory } = props;
  const messageActive = useMessageActivity();
  const pageActive = usePageActivity();
  const markdown = useMemo(() => prepareAssistantMarkdown(content, workingDirectory), [content, workingDirectory]);
  return (
    <Streamdown mode={isStreaming ? 'streaming' : 'static'} parseIncompleteMarkdown={isStreaming}
      isAnimating={isStreaming && messageActive && pageActive} components={MARKDOWN_COMPONENTS}
      controls={controls} plugins={isStreaming ? streamingPlugins : plugins}>
      {markdown}
    </Streamdown>
  );
});
