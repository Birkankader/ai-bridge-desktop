import React, { useState } from 'react';

interface MessageBoxProps {
  children: React.ReactNode;
  /** Enable the max-height limit (default: true). When true, collapses beyond 280px */
  collapsible?: boolean;
  className?: string;
}

/**
 * Box component in the user-message style.
 * Shares the bg-surface-hover border border-border-default rounded-lg style.
 *
 * A collapsible box shows at most 280px until it is expanded, by a click or by Enter or Space
 * while it has the focus. Expanded, it shows as much as it can, capped at 80vh so the reply
 * underneath is never fully buried, and scrolls inside once it hits that.
 */
export const MessageBox: React.FC<MessageBoxProps> = ({ children, collapsible = true, className }) => {
  const [isExpanded, setIsExpanded] = useState(false);
  const toggle = () => setIsExpanded(!isExpanded);

  return (
    <div
      data-message-box
      className={`bg-surface-hover border border-border-default rounded-lg px-[8px] py-[3.5px] ${
        collapsible && !isExpanded ? 'max-h-[280px] overflow-hidden' : ''
      } ${collapsible && isExpanded ? 'max-h-[80vh] overflow-y-auto overscroll-contain' : ''} ${
        collapsible ? 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus' : ''
      } ${className ?? ''}`}
      onClick={collapsible ? toggle : undefined}
      tabIndex={collapsible ? 0 : undefined}
      aria-expanded={collapsible ? isExpanded : undefined}
      onKeyDown={collapsible ? (event) => {
        // Only the box itself: a key pressed in something inside it belongs to that.
        if (event.target !== event.currentTarget || (event.key !== 'Enter' && event.key !== ' ')) return;
        event.preventDefault();
        toggle();
      } : undefined}
    >
      {children}
    </div>
  );
};
