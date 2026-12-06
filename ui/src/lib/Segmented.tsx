/** Neutral segmented choice as drawn in design jet-01 (tray 3 px padding, 24 px options, 12 px text,
 * active option on the hover surface). cscl-ui's SegmentedControl renders accent chips instead.
 * shortcut: local component; propose a `neutral` variant to cscl-ui and switch to it. */
export function Segmented<T extends string>({ value, options, onChange, ariaLabel }: {
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (v: T) => void;
  ariaLabel: string;
}) {
  return (
    <div role="radiogroup" aria-label={ariaLabel} className="flex flex-wrap gap-1 rounded-md border border-border bg-surface-raised p-[3px]">
      {options.map((o) => {
        const on = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={on}
            onClick={() => onChange(o.value)}
            className={`flex h-6 items-center whitespace-nowrap rounded-md px-2.5 text-xs font-medium ${on ? "bg-surface-hover text-text" : "text-text-muted hover:bg-surface-hover hover:text-text"}`}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}
