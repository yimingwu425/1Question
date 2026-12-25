import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { ChevronDown } from 'lucide-react';

export type FacetOption = {
  value: string;
  label: string;
  key?: string;
};

export function MultiFacetSelect({
  label,
  options,
  selected,
  onToggle,
  onClear,
}: {
  label: string;
  options: FacetOption[];
  selected: string[];
  onToggle: (value: string) => void;
  onClear: () => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const labelId = useId();
  const valueId = useId();
  const panelId = useId();

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const first = listRef.current?.querySelector<HTMLInputElement>('input[type="checkbox"]');
    first?.focus();
  }, [open]);

  function onListKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const boxes = Array.from(
      listRef.current?.querySelectorAll<HTMLInputElement>('input[type="checkbox"]') || [],
    );
    if (!boxes.length) return;
    event.preventDefault();
    const index = boxes.indexOf(document.activeElement as HTMLInputElement);
    if (event.key === 'Home') boxes[0].focus();
    else if (event.key === 'End') boxes[boxes.length - 1].focus();
    else if (event.key === 'ArrowDown') boxes[(index + 1) % boxes.length].focus();
    else if (event.key === 'ArrowUp') boxes[(index - 1 + boxes.length) % boxes.length].focus();
  }

  const summary =
    selected.length === 0
      ? '不限'
      : selected.length === 1
        ? options.find((o) => o.value === selected[0])?.label || selected[0]
        : `已选 ${selected.length} 项`;

  return (
    <div className="facet-field" ref={rootRef}>
      <span id={labelId} className="facet-label">
        {label}
      </span>
      <button
        ref={triggerRef}
        type="button"
        className={'facet-trigger' + (selected.length > 0 ? ' has-selection' : '')}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={panelId}
        aria-labelledby={`${labelId} ${valueId}`}
        onClick={() => setOpen((v) => !v)}
      >
        <span id={valueId} className="facet-trigger-text">
          {summary}
        </span>
        {selected.length > 0 && (
          <span className="facet-trigger-count" aria-hidden="true">
            {selected.length}
          </span>
        )}
        <ChevronDown size={14} className={'facet-chevron' + (open ? ' open' : '')} />
      </button>
      {open && (
        <div
          id={panelId}
          role="dialog"
          aria-label={label}
          className="facet-popover"
          onKeyDown={onListKeyDown}
        >
          <div className="facet-popover-head">
            <span>{selected.length > 0 ? `已选 ${selected.length} 项` : '可多选'}</span>
            {selected.length > 0 && (
              <button type="button" className="text-button facet-clear" onClick={onClear}>
                清空
              </button>
            )}
          </div>
          <div className="facet-option-list" ref={listRef}>
            {!options.length ? (
              <p className="facet-empty">暂无可选项</p>
            ) : (
              options.map((option) => {
                const checked = selected.includes(option.value);
                return (
                  <label key={option.key || option.value} className="facet-option">
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => onToggle(option.value)}
                    />
                    <span>{option.label}</span>
                  </label>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
