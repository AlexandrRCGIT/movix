import { useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Check, ChevronDown, Search } from "lucide-react";
import "./MenuSelect.css";

type Option = { id: string; label: string; shortLabel?: string; disabled?: boolean };
type Props = {
  label: string;
  value?: string;
  options: Option[];
  onChange: (id: string) => void;
  icon?: ReactNode;
  search?: string;
  en?: boolean;
};

export function MenuSelect({ label, value, options, onChange, icon, search, en }: Props) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const current = options.find(o => o.id === value);
  const filtered = options.filter(o => o.label.toLowerCase().includes(query.trim().toLowerCase()));

  // A top-layer popover stays above the video and outside clipped scroll areas.
  function position() {
    const menu = panel.current!;
    const rect = trigger.current!.getBoundingClientRect();
    const above = rect.top - 22;
    const below = innerHeight - rect.bottom - 22;
    const up = below < 340 && above > below;
    const width = Math.min(innerWidth - 24, Math.max(rect.width, search ? 280 : 166));
    Object.assign(menu.style, {
      width: width + "px",
      left: Math.max(12, Math.min(rect.right - width, innerWidth - width - 12)) + "px",
      top: up ? "auto" : rect.bottom + 9 + "px",
      bottom: up ? innerHeight - rect.top + 9 + "px" : "auto",
      maxHeight: Math.max(90, up ? above : below) + "px",
    });
    menu.dataset.up = String(up);
  }

  useLayoutEffect(() => {
    if (!open) return;
    const menu = panel.current!;
    const active = menu.querySelector<HTMLButtonElement>('[aria-checked=true]') ??
      menu.querySelector<HTMLButtonElement>("button:enabled");
    active?.scrollIntoView({ block: "nearest", behavior: "instant" });
    (menu.querySelector("input") ?? active)?.focus({ preventScroll: true });
    const close = () => { if (menu.matches(":popover-open")) menu.hidePopover(); };
    window.addEventListener("resize", close);
    window.addEventListener("scroll", close);
    return () => {
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", close);
    };
  }, [open]);

  function dismiss() {
    panel.current?.hidePopover();
    trigger.current?.focus({ preventScroll: true });
  }

  return <div className="menu-select">
    <button ref={trigger} type="button" className="menu-trigger" popoverTarget={id}
      aria-haspopup="menu" aria-expanded={open} aria-label={label + " · " + (current?.label ?? "")}
      onKeyDown={e => {
        if (["ArrowDown", "ArrowUp"].includes(e.key)) {
          e.preventDefault();
          panel.current?.showPopover();
        }
      }}>
      {icon}<span>{current?.shortLabel ?? current?.label ?? label}</span><ChevronDown size={14} />
    </button>
    <div id={id} ref={panel} popover="auto" className="menu-pop"
      onBeforeToggle={e => { if (e.newState === "open") position(); }}
      onToggle={e => {
        setOpen(e.newState === "open");
        if (e.newState === "closed") setQuery("");
      }}
      onBlur={e => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && e.relatedTarget !== trigger.current) {
          e.currentTarget.hidePopover();
        }
      }}
      onKeyDown={e => {
        e.stopPropagation();
        if (e.key === "Escape") { e.preventDefault(); dismiss(); return; }
        const items = Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>("button:enabled"));
        const index = items.findIndex(el => el === e.target);
        if (index < 0 && e.key === "Enter" && !e.nativeEvent.isComposing) {
          e.preventDefault();
          items[0]?.click();
        }
        if (!items.length || !["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
        if (index < 0 && (e.key === "Home" || e.key === "End")) return;
        e.preventDefault();
        const next = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 :
          e.key === "ArrowUp" ? (index <= 0 ? items.length - 1 : index - 1) : (index + 1) % items.length;
        items[next].focus({ preventScroll: true });
        items[next].scrollIntoView({ block: "nearest" });
      }}>
      {search ? <label className="menu-search"><Search size={15}/>
        <input type="search" aria-label={search} placeholder={search} value={query}
          onChange={e => setQuery(e.target.value)} />
      </label> : <div className="menu-label">{label}</div>}
      <div role="menu" aria-label={label} className="menu-options">
        {filtered.map(option => <button type="button" key={option.id} role="menuitemradio"
          aria-checked={option.id === value} disabled={option.disabled}
          onClick={() => {
            dismiss();
            if (option.id !== value) onChange(option.id);
          }}>
          <span>{option.label}</span>{option.id === value && <Check size={15}/>}
        </button>)}
        {!filtered.length && <p role="status">{en ? "No matches" : "Ничего не найдено"}</p>}
      </div>
    </div>
  </div>;
}
