import {HTMLProps, ReactNode} from "react";

interface Props extends HTMLProps<HTMLButtonElement> {
    type?: "submit" | "reset" | "button" | undefined;
    className?: string;
    children?: ReactNode;
    onClick?: () => void;
}

/**
 * A chip in the composer's bottom row (permission mode, model, effort): a quiet
 * 28px control that gains a background on hover, as on board 2A.
 *
 * `whitespace-nowrap` + `min-w-0` keep the row intact when space runs out: a
 * tag shrinks and ellipsizes instead of wrapping onto a second line and pushing
 * its siblings apart. Label lengths are not ours to control — a custom model
 * catalog can hand us a much longer name than the Anthropic one, and a
 * translated label can be longer still — so the row has to survive any of them
 * (issue #217).
 */
export function Tag(props: Props) {
    const {type = 'button', title = '', className = '', children, onClick, disabled, ...res} = props;

    return (
        <button
            type={type}
            className={`
                inline-flex h-[28px] items-center gap-[4px] ps-[10px] pe-[8px] rounded-[7px]
                text-[1rem] font-normal transition-colors
                min-w-0 whitespace-nowrap
                focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus
                ${disabled
                    ? 'text-text-tertiary cursor-default'
                    : 'text-text-primary cursor-pointer hover:bg-surface-hover'
                }
                ${className}
            `}
            title={title}
            onClick={onClick}
            disabled={disabled}
            {...res}
        >
            {children}
        </button>
    )
}
