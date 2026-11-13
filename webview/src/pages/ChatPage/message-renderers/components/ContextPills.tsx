import React from 'react';
import { Context, ContextType } from '../../../../types';
import { getAdapter } from '../../../../adapters';

interface ContextPillsProps {
  context: Context[];
}

function getDisplayName(ctx: Context): string {
  if (!ctx.path) return ctx.type;
  // Strip trailing slashes, then take the last segment
  const trimmedPath = ctx.path.replace(/\/+$/, '');
  const name = trimmedPath.split('/').pop() || ctx.path;
  if (ctx.type === ContextType.Selection && ctx.startLine != null && ctx.endLine != null) {
    return `${name}:${ctx.startLine}-${ctx.endLine}`;
  }
  // Restore the trailing slash for folders
  if (ctx.path.endsWith('/')) {
    return name + '/';
  }
  return name;
}

function handleOpenFile(filePath: string | undefined) {
  if (!filePath) return;
  getAdapter().openFile(filePath).catch((err) => {
    console.error('[ContextPills] Failed to open file:', err);
  });
}

function isFolder(ctx: Context): boolean {
  return !!ctx.path && ctx.path.endsWith('/');
}

const FolderIcon = () => (
  <svg className="w-3.5 h-3.5 text-text-secondary shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
  </svg>
);

const FileIcon = () => (
  <svg className="w-3.5 h-3.5 text-text-secondary shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
    <polyline points="14 2 14 8 20 8" />
  </svg>
);

export const ContextPills: React.FC<ContextPillsProps> = ({ context }) => {
  if (!context || context.length === 0) {
    return null;
  }

  return (
    <div className="flex flex-wrap gap-2">
      {context.map((ctx, idx) => (
        <button
          type="button"
          key={ctx.path ? `${ctx.type}-${ctx.path}` : `ctx-${idx}`}
          className="flex items-center gap-1.5 rounded-md bg-surface-overlay border border-border-default px-2 py-1 cursor-pointer hover:bg-surface-tooltip/50 hover:border-border-strong transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          title={ctx.path}
          onClick={() => handleOpenFile(ctx.path)}
        >
          {isFolder(ctx) ? <FolderIcon /> : <FileIcon />}
          <span className="text-caption text-text-secondary truncate max-w-[160px]">
            {getDisplayName(ctx)}
          </span>
        </button>
      ))}
    </div>
  );
};
