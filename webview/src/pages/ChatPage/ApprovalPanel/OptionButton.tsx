import {useEffect, useRef} from "react";
import {cn} from "@/utils/cn";
import {keyboardIsBusyElsewhere} from "@/components/escapeLayer";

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
        if (!isFocused) return;
        // The initial focus is a courtesy (Enter answers right away); it yields to a draft in progress
        // and to an open list.
        if (!mounted.current && keyboardIsBusyElsewhere(ref.current)) return;
        ref.current?.focus();
    }, [isFocused]);
    // Below the effect that asks, and taken back: in strict mode React runs both a second time.
    useEffect(() => {
        mounted.current = true;
        return () => { mounted.current = false; };
    }, []);

    return (
        <button
            type="button"
            data-approval-option
            data-card-focus={isFocused || undefined}
            aria-keyshortcuts={option.key}
            disabled={disabled}
            ref={ref}
            onClick={onClick}
            // An Enter still held from before the card came is no answer to it.
            onKeyDown={event => { if (event.repeat && event.key === 'Enter') event.preventDefault(); }}
            tabIndex={0}
            onFocus={onFocus}
            className={cn(
                'flex min-h-[40px] w-full items-center gap-[10px] rounded-[9px] px-[14px] py-[6px] text-start text-title font-medium',
                'select-none outline-none transition-colors duration-100 disabled:cursor-default disabled:opacity-60',
                primary
                    ? 'bg-accent-primary text-accent-primary-fg hover:bg-accent-primary-hover'
                    : 'border border-border-default bg-surface-raised text-text-primary hover:bg-surface-hover',
                isFocused && (primary
                    ? 'ring-2 ring-border-focus ring-offset-2 ring-offset-surface-raised'
                    : 'border-border-focus bg-accent-primary-subtle'),
            )}
        >
            <span className={cn('w-[12px] shrink-0 text-label tabular-nums', primary ? 'opacity-80' : 'text-text-tertiary')}>{option.key}</span>
            <span className="min-w-0 flex-1 break-words">{option.label}</span>
            {primary && (
                <kbd
                    aria-hidden="true"
                    className="shrink-0 rounded border border-current/40 px-[6px] py-px font-mono text-caption font-normal opacity-80"
                >
                    Enter
                </kbd>
            )}
        </button>
    );
}
