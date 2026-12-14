import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, Search } from "lucide-react";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";

interface WorkspaceModelComboboxProps {
  id?: string;
  ariaLabel: string;
  pickerAriaLabel: string;
  datalistId?: string;
  models: string[];
  value: string;
  placeholder?: string;
  disabled?: boolean;
  compact?: boolean;
  onChange: (value: string) => void;
}

export function WorkspaceModelCombobox({
  id,
  ariaLabel,
  pickerAriaLabel,
  datalistId,
  models,
  value,
  placeholder = "输入模型 ID，或点右侧选择",
  disabled = false,
  compact = false,
  onChange,
}: WorkspaceModelComboboxProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const composingRef = useRef(false);
  const externalValueRef = useRef(value);
  const [draft, setDraft] = useState(value);
  const searchInputRef = useRef<HTMLInputElement>(null);

  useLayoutEffect(() => {
    externalValueRef.current = value;
    if (!composingRef.current) {
      setDraft(value);
    }
  }, [value]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const timer = window.setTimeout(() => {
      searchInputRef.current?.focus();
    }, 0);
    return () => window.clearTimeout(timer);
  }, [open]);

  const commit = (nextValue: string) => {
    setDraft(nextValue);
    if (nextValue !== externalValueRef.current) {
      externalValueRef.current = nextValue;
      onChange(nextValue);
    }
  };

  const filteredModels = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) return models;
    return models.filter((model) => model.toLowerCase().includes(trimmed));
  }, [models, query]);

  return (
    <div className="flex min-w-0 flex-1 items-center gap-1">
      <input
        id={id}
        aria-label={ariaLabel}
        autoComplete="off"
        spellCheck={false}
        className={
          compact
            ? "min-w-0 flex-1 rounded border border-slate-200 bg-white px-2 py-1 text-xs text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
            : "workspace-model-input w-full min-w-0 flex-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-900 dark:border-slate-700 dark:text-slate-100"
        }
        placeholder={placeholder}
        value={draft}
        disabled={disabled}
        onChange={(event) => {
          const nextValue = event.currentTarget.value;
          if (composingRef.current) {
            setDraft(nextValue);
            return;
          }
          commit(nextValue);
        }}
        onCompositionStart={(event) => {
          composingRef.current = true;
          setDraft(event.currentTarget.value);
        }}
        onCompositionEnd={(event) => {
          composingRef.current = false;
          commit(event.currentTarget.value);
        }}
        onBlur={(event) => {
          if (composingRef.current) {
            composingRef.current = false;
            commit(event.currentTarget.value);
          } else {
            externalValueRef.current = value;
            setDraft(value);
          }
        }}
      />
      {datalistId && (
        <datalist id={datalistId}>
          {models.map((model) => (
            <option key={model} value={model} />
          ))}
        </datalist>
      )}
      {models.length > 0 && (
        <Popover open={open && !disabled} onOpenChange={setOpen}>
          <PopoverTrigger asChild>
            <button
              type="button"
              aria-label={pickerAriaLabel}
              title="浏览并搜索全部可用模型"
              disabled={disabled}
              className="inline-flex h-[32px] w-7 shrink-0 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
            >
              <ChevronDown aria-hidden="true" size={14} />
            </button>
          </PopoverTrigger>
          <PopoverContent
            align="end"
            sideOffset={4}
            collisionPadding={8}
            className="z-[200] w-72 rounded-xl border border-slate-200 bg-white p-2 text-slate-900 shadow-xl dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
          >
            <div className="flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 dark:border-slate-700 dark:bg-slate-800">
              <Search aria-hidden="true" size={13} className="text-slate-400" />
              <input
                ref={searchInputRef}
                type="text"
                aria-label="筛选模型列表"
                placeholder={`搜索全部 ${models.length} 个模型…`}
                value={query}
                onChange={(event) => setQuery(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (
                    event.key === "Enter" &&
                    !event.nativeEvent.isComposing &&
                    event.nativeEvent.keyCode !== 229 &&
                    filteredModels.length > 0
                  ) {
                    event.preventDefault();
                    commit(filteredModels[0]);
                    setOpen(false);
                  }
                }}
                className="w-full bg-transparent text-xs outline-none placeholder:text-slate-400"
              />
            </div>
            <div
              role="listbox"
              aria-label={`${ariaLabel}候选列表`}
              className="mt-1.5 max-h-52 space-y-0.5 overflow-y-auto pr-0.5"
            >
              {filteredModels.length > 0 ? (
                filteredModels.map((model) => {
                  const selected = model === value.trim();
                  return (
                    <button
                      key={model}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      onClick={() => {
                        commit(model);
                        setOpen(false);
                      }}
                      className={`flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left font-mono text-xs transition-colors ${
                        selected
                          ? "bg-blue-50 font-medium text-blue-700 dark:bg-blue-950/60 dark:text-blue-300"
                          : "hover:bg-slate-100 dark:hover:bg-slate-800"
                      }`}
                    >
                      <span className="truncate">{model}</span>
                      {selected && (
                        <Check
                          aria-hidden="true"
                          size={13}
                          className="shrink-0 text-blue-600 dark:text-blue-400"
                        />
                      )}
                    </button>
                  );
                })
              ) : (
                <p className="px-2 py-3 text-center text-xs text-slate-500">
                  无匹配模型，可直接在输入框手填模型 ID
                </p>
              )}
            </div>
          </PopoverContent>
        </Popover>
      )}
    </div>
  );
}
