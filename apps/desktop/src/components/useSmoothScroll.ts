import { useEffect } from "react";

// Smooth coarse wheel steps only. Trackpads already supply momentum.
export function useSmoothScroll() {
  useEffect(() => {
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    let frame = 0;
    let target: Element | null = null;
    let destination = 0;
    let last = 0;

    function stop() {
      cancelAnimationFrame(frame);
      frame = 0;
      target = null;
    }

    function tick(now: number) {
      if (!target?.isConnected || reduced.matches) return stop();
      const distance = destination - target.scrollTop;
      const amount = 1 - Math.exp(-Math.min(64, Math.max(1, now - last)) / 54);
      last = now;
      const before = target.scrollTop;
      target.scrollTo({ top: before + distance * amount, behavior: "instant" });
      if (Math.abs(distance) < 1 || target.scrollTop === before) {
        target.scrollTo({ top: destination, behavior: "instant" });
        return stop();
      }
      frame = requestAnimationFrame(tick);
    }

    function wheel(event: WheelEvent) {
      if (event.defaultPrevented || !event.cancelable || event.ctrlKey || event.shiftKey ||
          event.deltaX || reduced.matches || !(event.target instanceof Element)) return stop();
      const delta = event.deltaY * (event.deltaMode === 1 ? 18 : event.deltaMode === 2 ? innerHeight : 1);
      if (Math.abs(delta) < 48) return stop();
      const scroller = event.target.closest("dialog, .episode-list, .genre-grid, .menu-options") ??
        (event.target.closest(".movex") ? document.scrollingElement : null);
      if (!scroller || scroller.scrollHeight <= scroller.clientHeight) return stop();
      event.preventDefault();
      if (target !== scroller || (destination - scroller.scrollTop) * delta < 0) {
        destination = scroller.scrollTop;
      }
      target = scroller;
      destination = Math.max(0, Math.min(scroller.scrollHeight - scroller.clientHeight, destination + delta));
      if (!frame) {
        last = performance.now() - 12;
        frame = requestAnimationFrame(tick);
      }
    }

    document.addEventListener("wheel", wheel, { passive: false });
    document.addEventListener("pointerdown", stop, true);
    document.addEventListener("keydown", stop, true);
    return () => {
      stop();
      document.removeEventListener("wheel", wheel);
      document.removeEventListener("pointerdown", stop, true);
      document.removeEventListener("keydown", stop, true);
    };
  }, []);
}
