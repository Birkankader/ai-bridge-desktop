import {ReactElement, ReactNode} from "react";
import Tippy from "@tippyjs/react/headless";
import {TOOLTIP_CLASS, TOOLTIP_DELAY_MS} from "@/utils/tooltipLayer";

/**
 * Hover tooltip rendered in JS (Tippy headless), for what a `title` attribute
 * cannot carry: content that is more than a line of words, or that the pointer
 * must reach (`interactive`, a link in it). A plain `title` is drawn by the
 * tooltip layer (`utils/tooltipLayer`) in the same look and after the same delay,
 * so text-only tooltips stay a `title`.
 *
 * Tippy clones `children` to attach its ref (no wrapper DOM node), so the child's
 * own layout — `truncate`, flex, click handlers — is preserved. `children` must
 * therefore be a single ref-accepting element. When `content` is empty the child
 * is returned untouched, so callers can pass a maybe-undefined value.
 */
interface Props {
    content?: ReactNode;
    children: ReactElement;
    placement?: "top" | "bottom" | "left" | "right";
    /**
     * Keep the tooltip open while the pointer moves onto it (so it can hold
     * clickable content like a link). Adds a small close delay and renders into
     * <body> so it isn't clipped by an overflow ancestor.
     */
    interactive?: boolean;
}

export function Tooltip(props: Props) {
    const {content, children, placement = "top", interactive = false} = props;
    if (content === undefined || content === null || content === "") return children;

    return (
        <Tippy
            placement={placement}
            offset={[0, 4]}
            delay={[TOOLTIP_DELAY_MS, interactive ? 120 : 0]}
            interactive={interactive}
            appendTo={interactive ? () => document.body : undefined}
            render={(attrs) => (
                <div
                    className={`${TOOLTIP_CLASS} z-50`}
                    {...attrs}
                >
                    {content}
                </div>
            )}
        >
            {children}
        </Tippy>
    );
}
