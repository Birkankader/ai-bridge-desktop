import {useEffect, useRef} from "react";
import {cn} from "@/utils/cn";
import {draftInProgressElsewhere} from "@/utils/typingTarget";

export interface OptionItem {
    key: string;
    label: string;
}

interface Props {
    option: OptionItem;
    disabled?: boolean;
    isFocused: boolean;
    /** The answer Enter gives (the first option): drawn as the card's one solid button. */
    primary?: boolean;
    onClick: () => void;
    onFocus: () => void;
}

export function OptionButton(props: Props) {
    const {option, disabled = false, isFocused = false, primary = false, onClick, onFocus} = props;
    const ref = useRef<HTMLButtonElement>(null);
    const mounted = useRef(false);

    useEffect(() => {
        const first = !mounted.current;
        mounted.current = true;
        if (!isFocused) return;
        // The initial focus is a courtesy (Enter answers right away); it yields to a draft in progress.
        if (first && draftInProgressElsewhere(ref.current)) return;
        ref.current?.focus();
    }, [isFocused]);

    return (
        <button
            type="button"
            data-approval-option
            aria-keyshortcuts={option.key}
            disabled={disabled}
            ref={ref}
            onClick={onClick}
            tabIndex={0}
            onFocus={onFocus}
            className={cn(
                'flex min-h-[40px] w-full items-center gap-[10px] rounded-[9px] px-[14px] py-[6px] text-start text-[1.0769rem] font-medium',
                'select-none outline-none transition-colors duration-100 disabled:cursor-default disabled:opacity-60',
                primary
                    ? 'bg-accent-primary text-accent-primary-fg hover:bg-accent-primary-hover'
                    : 'border border-border-default bg-surface-raised text-text-primary hover:bg-surface-hover',
                isFocused && (primary
                    ? 'ring-2 ring-border-focus ring-offset-2 ring-offset-surface-raised'
                    : 'border-border-focus bg-accent-primary-subtle'),
            )}
        >
            <span className={cn('w-[12px] shrink-0 text-[0.923rem] tabular-nums', primary ? 'opacity-80' : 'text-text-tertiary')}>{option.key}</span>
            <span className="min-w-0 flex-1 break-words">{option.label}</span>
            {primary && (
                <kbd
                    aria-hidden="true"
                    className="shrink-0 rounded border border-current/40 px-[6px] py-px font-mono text-[0.846rem] font-normal opacity-80"
                >
                    Enter
                </kbd>
            )}
        </button>
    );
}
