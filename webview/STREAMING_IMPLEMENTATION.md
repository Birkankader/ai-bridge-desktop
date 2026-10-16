# WebView Streaming Response Handler Implementation

## Overview

Phase 1.4 complete: implementation of the handler that displays Claude's streaming responses in the WebView UI

## Implemented components

### 1. hooks/useStreaming.ts
Streaming state management hook

**Key features:**
- Streaming state tracking (idle, streaming, paused, error)
- Buffer management and chunk queuing
- requestAnimationFrame-based throttling (60fps)
- Integrates with the useBridge hook to receive IPC messages

**API:**
```typescript
const {
  state,              // current streaming state
  buffer,             // accumulated buffer of the current message
  currentMessageId,   // ID of the message being streamed
  isPaused,           // paused state
  pause,              // pause
  resume,             // resume
  reset,              // reset state
  getBufferForMessage // look up the buffer of a specific message
} = useStreaming(options);
```

**Performance optimizations:**
- RAF-based chunk flushing guarantees render performance
- Maximum buffer size limit (default 100KB)
- Throttling prevents unnecessary re-renders

### 2. components/StreamingMessage.tsx
Streaming message renderer

**Key features:**
- Incremental markdown rendering with the Streamdown library
- Typing animation effect
- Shiki-based code block syntax highlighting
- Handling of incomplete markdown (unfinished code fences, etc.)

**Usage example:**
```tsx
<StreamingMessage
  content={messageContent}
  isStreaming={isCurrentlyStreaming}
  className="custom-class"
/>
```

**Characteristics:**
- Automatic dark/light theme support (Shiki)
- Visual indicator while streaming (dot animation)
- Cursor shown on incomplete code blocks

### 3. components/MessageList.tsx
Message list container

**Key features:**
- Message grouping by date
- Auto-scroll (when the user has not scrolled manually)
- Position retention based on a scroll anchor
- Retry/copy action buttons

**Usage example:**
```tsx
<MessageList
  messages={messages}
  streamingMessageId={currentStreamingId}
  onRetry={handleRetry}
  onCopy={handleCopy}
/>
```

**UX optimizations:**
- Scroll position detection and a "scroll to bottom" button
- Action buttons shown on message hover
- Tool use (ToolUse) status display
- Context information display

### 4. utils/markdownParser.ts
Markdown utilities

**Key functions:**
- `extractCodeBlocks()` - extract code blocks
- `isMarkdownComplete()` - check markdown completeness
- `isInsideCodeBlock()` - check whether inside a code block
- `escapeHtml()` - HTML escaping
- `formatCode()` - code formatting
- `detectLanguage()` - automatic code language detection

## Tech stack

- **React 18** - UI framework
- **TypeScript** - type safety
- **Streamdown 2.1** - streaming markdown rendering
- **Shiki** - syntax highlighting
- **Tailwind CSS** - styling
- **JCEF** - WebView hosting (JetBrains)

## Integration guide

### IPC message protocol

The Kotlin bridge must send the following messages:

```typescript
// Streaming start
{
  type: 'stream:start',
  payload: { messageId: string }
}

// Chunk received
{
  type: 'stream:chunk',
  payload: { messageId: string, delta: string }
}

// Streaming end
{
  type: 'stream:end',
  payload: { messageId: string }
}

// Error occurred
{
  type: 'stream:error',
  payload: { error: string }
}
```

### Usage example

See `examples/StreamingExample.tsx` for a full integration example:

```tsx
import { useStreaming, useChat } from './hooks';
import { MessageList } from './components';

function ChatPanel() {
  const { messages, isStreaming, streamingMessageId } = useChat();
  const { state, buffer } = useStreaming();

  return (
    <MessageList
      messages={messages}
      streamingMessageId={streamingMessageId}
    />
  );
}
```

## File structure

```
webview/src/
├── hooks/
│   ├── useStreaming.ts          # streaming state management
│   └── index.ts                 # Export
├── components/
│   ├── StreamingMessage.tsx     # markdown renderer
│   ├── MessageList.tsx          # message list
│   └── index.ts                 # Export
├── utils/
│   └── markdownParser.ts        # markdown utilities
└── examples/
    └── StreamingExample.tsx     # integration example
```

## Verified

### TypeScript compilation
```bash
npm run lint
# ✓ No errors
```

### Production build
```bash
npm run build
# ✓ Built successfully
# Output: ../src/main/resources/webview/
```

### Bundle size
- index.js: 612.26 kB (gzipped: 191.58 kB)
- index.css: 18.83 kB (gzipped: 4.37 kB)

## Next steps

1. **Phase 1.5** - Implement the tool use permission dialog
2. **Phase 1.6** - Implement the diff card component
3. Wire up the IPC message protocol with the Kotlin plugin
4. Test real Claude API streaming responses

## References

- [Streamdown documentation](https://github.com/jjaimealeman/streamdown)
- [Shiki themes](https://shiki.style/themes)
- [JetBrains Platform UI Guidelines](https://plugins.jetbrains.com/docs/intellij/user-interface-components.html)
