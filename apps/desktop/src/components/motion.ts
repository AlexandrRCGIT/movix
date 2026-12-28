import { useLayoutEffect, useRef } from "react";
import { flushSync } from "react-dom";

type Motion = "page" | "forward" | "back" | "swap";

// Snapshot only for discrete changes. Inputs and continuous scrolling stay live.
export function transitionView(update: () => void, motion: Motion = "swap") {
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) {
    update();
    return;
  }
  const root = document.documentElement;
  const transition = document.startViewTransition(() => {
    root.dataset.motion = motion;
    flushSync(update);
  });
  // Rapid navigation can replace the snapshot before its first frame.
  void transition.ready.catch(error => {
    if (error.name !== "AbortError") console.warn("View transition unavailable", error);
  });
  const clear = () => {
    if (active === transition) {
      delete root.dataset.motion;
      active = undefined;
    }
  };
  active = transition;
  void transition.finished.then(clear, clear);
}

let active: ViewTransition | undefined;

// The buttons keep their natural widths, including when the locale changes.
export function useSelectionTrack(selected: string, locale: string) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const group = ref.current;
    if (!group) return;
    const current = group.querySelector<HTMLElement>('[aria-selected="true"], [aria-pressed="true"]');
    group.classList.toggle("has-selection", !!current);
    if (!current) return;
    const measure = () => {
      group.style.setProperty("--track-x", current.offsetLeft + "px");
      group.style.setProperty("--track-width", current.offsetWidth + "px");
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(group);
    observer.observe(current);
    return () => observer.disconnect();
  }, [selected, locale]);
  return ref;
}
