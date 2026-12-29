import { useEffect } from 'react';
import { ChangeExplanationPage } from '@/pages/BoardPage/explanation/ExplanationPage';
import { closeChangeExplanation, useChangeExplanation } from './changeExplanation';

/**
 * Draws the explanation that was asked for from the summary or the Git view, over the chat. In the
 * Ledger view it is a page of its own under the chat's header (`top`), which is the window's title
 * bar and stays in reach; elsewhere it is a dialog and this frame holds nothing.
 */
export function ChangeExplanationHost({ top }: { top: number }) {
  const folder = useChangeExplanation();
  // It does not wait behind another page for the user to come back.
  useEffect(() => closeChangeExplanation, []);
  if (!folder) return null;
  return (
    <div className="absolute inset-x-0 bottom-0 z-40" style={{ top }}>
      <ChangeExplanationPage key={folder} folder={folder} onClose={closeChangeExplanation} />
    </div>
  );
}
