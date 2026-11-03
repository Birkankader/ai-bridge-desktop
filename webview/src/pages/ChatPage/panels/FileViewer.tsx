import { useEffect, useRef, useState } from 'react';
import { ArrowPathIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useThemeContext } from '@/contexts/ThemeContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { highlightSource } from '@/utils/codePlugin';
import { languageOf } from './panelFiles';

interface ReadAnswer {
  status?: string;
  error?: string;
  content?: string;
  bytes?: number;
  tooLarge?: boolean;
  limit?: number;
  binary?: boolean;
}

/**
 * The read-only viewer for one file: syntax colour from the app's own highlighter,
 * line numbers, a named limit when the file is too large. Nothing here edits.
 */
export function FileViewer({
  workingDir,
  path,
  reveal = null,
  onClose,
}: {
  workingDir: string;
  path: string;
  /** Scroll to and mark this line (from 1). A new object asks again for the same line. */
  reveal?: { line: number } | null;
  onClose: () => void;
}) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const { isDark } = useThemeContext();
  const [answer, setAnswer] = useState<ReadAnswer | null>(null);
  const [html, setHtml] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let live = true;
    setAnswer(null);
    setHtml(null);
    setLoading(true);
    void send<ReadAnswer>(MessageType.READ_PROJECT_FILE, { workingDir, path })
      .then((result) => {
        if (live) setAnswer(result ?? {});
      })
      .catch((error: unknown) => {
        if (!live) return;
        setAnswer({ status: 'error', error: error instanceof Error ? error.message : String(error) });
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [send, workingDir, path]);

  const content = typeof answer?.content === 'string' ? answer.content : '';
  const shown = !answer?.tooLarge && !answer?.binary ? content : '';

  useEffect(() => {
    let live = true;
    setHtml(null);
    if (!shown) return;
    void highlightSource(shown, languageOf(path), isDark).then((result) => {
      if (live) setHtml(result);
    });
    return () => {
      live = false;
    };
  }, [shown, path, isDark]);

  // After the content is in the document, whichever form it took: both draw `.line` per line.
  useEffect(() => {
    const root = body.current;
    if (!root) return;
    root.querySelectorAll('.workbench-file-line-target').forEach((row) => row.classList.remove('workbench-file-line-target'));
    if (!reveal || !shown) return;
    const row = root.querySelectorAll('.line')[reveal.line - 1];
    row?.classList.add('workbench-file-line-target');
    row?.scrollIntoView?.({ block: 'center' });
  }, [reveal, shown, html]);

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-border-subtle px-2 py-1">
        <span className="min-w-0 flex-1 truncate font-mono text-[0.8461rem] text-text-secondary" dir="ltr" title={path}>
          {path}
        </span>
        {!!answer?.bytes && (
          <span className="shrink-0 text-[0.7692rem] text-text-tertiary">
            {t('files.bytes', { bytes: String(answer.bytes) })}
          </span>
        )}
        {loading && <ArrowPathIcon className="h-3.5 w-3.5 animate-spin text-text-tertiary" aria-hidden />}
        <button
          type="button"
          onClick={onClose}
          className="shrink-0 rounded px-1.5 py-0.5 text-[0.8461rem] text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {t('files.closeViewer')}
        </button>
      </div>
      <div ref={body} className="workbench-panel-scroll min-h-0 flex-1 overflow-auto">
        {answer?.status === 'error' && (
          <p role="alert" className="p-3 text-[0.923rem] text-state-error-fg">
            {answer.error}
          </p>
        )}
        {answer?.tooLarge && (
          <p role="status" className="p-3 text-[0.923rem] text-state-warning-fg">
            {t('files.tooLarge', {
              limit: String(Math.round((answer.limit ?? 0) / 1024)),
              bytes: String(answer.bytes ?? 0),
            })}
          </p>
        )}
        {answer?.binary && (
          <p role="status" className="p-3 text-[0.923rem] text-text-secondary">
            {t('files.binary')}
          </p>
        )}
        {!!shown && (html
          ? <div className="workbench-file-code" dir="ltr" dangerouslySetInnerHTML={{ __html: html }} />
          : (
            <pre dir="ltr" className="m-0 p-3 font-mono text-[0.9rem] text-text-primary">
              {reveal
                ? shown.split('\n').map((line, index) => <span key={index} className="line block min-h-[1em]">{line}</span>)
                : shown}
            </pre>
          ))}
      </div>
    </div>
  );
}
