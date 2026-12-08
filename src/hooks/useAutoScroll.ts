import { useCallback, useEffect, useRef, useState } from 'react';
import type { DependencyList, RefObject } from 'react';

export interface UseAutoScrollOptions {
  threshold?: number;
  behavior?: ScrollBehavior;
  enabled?: boolean;
}

export interface UseAutoScrollResult {
  containerRef: RefObject<HTMLDivElement>;
  bottomRef: RefObject<HTMLDivElement>;
  isAtBottom: boolean;
  showScrollButton: boolean;
  scrollToBottom: (behavior?: ScrollBehavior) => void;
  handleScroll: () => void;
}

export function isNearBottom(
  metrics: { scrollHeight: number; scrollTop: number; clientHeight: number },
  threshold = 64
): boolean {
  const distanceFromBottom =
    metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight;
  return distanceFromBottom <= threshold;
}

export function useAutoScroll(
  deps: DependencyList,
  options: UseAutoScrollOptions = {}
): UseAutoScrollResult {
  const { threshold = 64, behavior = 'instant', enabled = true } = options;
  const containerRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const shouldAutoScrollRef = useRef<boolean>(true);
  const isProgrammaticScrollRef = useRef<boolean>(false);
  const [isAtBottom, setIsAtBottom] = useState<boolean>(true);
  const scrollTimeoutRef = useRef<number | null>(null);

  const scrollToBottom = useCallback(
    (overrideBehavior?: ScrollBehavior) => {
      shouldAutoScrollRef.current = true;
      setIsAtBottom(true);
      const scrollBehavior = overrideBehavior ?? 'smooth';
      const container = containerRef.current;
      if (container && typeof container.scrollTo === 'function') {
        isProgrammaticScrollRef.current = true;
        container.scrollTo({
          top: container.scrollHeight,
          behavior: scrollBehavior,
        });
        requestAnimationFrame(() => {
          isProgrammaticScrollRef.current = false;
        });
        return;
      }
      const bottom = bottomRef.current;
      if (bottom && typeof bottom.scrollIntoView === 'function') {
        bottom.scrollIntoView({ behavior: scrollBehavior });
      }
    },
    []
  );

  const handleScroll = useCallback(() => {
    if (isProgrammaticScrollRef.current) return;
    const container = containerRef.current;
    if (!container) return;
    const near = isNearBottom(container, threshold);
    shouldAutoScrollRef.current = near;
    setIsAtBottom(near);
  }, [threshold]);

  // Scroll after DOM updates - use requestAnimationFrame to ensure
  // the new content is rendered before scrolling
  useEffect(() => {
    if (!enabled || !shouldAutoScrollRef.current) return;

    // Clear any pending scroll
    if (scrollTimeoutRef.current !== null) {
      cancelAnimationFrame(scrollTimeoutRef.current);
    }

    // Use requestAnimationFrame to wait for the next paint after DOM updates
    scrollTimeoutRef.current = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (container) {
        isProgrammaticScrollRef.current = true;
        if (behavior === 'instant' || behavior === 'auto') {
          container.scrollTop = container.scrollHeight;
        } else if (typeof container.scrollTo === 'function') {
          container.scrollTo({
            top: container.scrollHeight,
            behavior,
          });
        }
        requestAnimationFrame(() => {
          isProgrammaticScrollRef.current = false;
        });
        return;
      }
      const bottom = bottomRef.current;
      if (bottom && typeof bottom.scrollIntoView === 'function') {
        bottom.scrollIntoView({ behavior });
      }
    });

    return () => {
      if (scrollTimeoutRef.current !== null) {
        cancelAnimationFrame(scrollTimeoutRef.current);
        scrollTimeoutRef.current = null;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, behavior, ...deps]);

  return {
    containerRef,
    bottomRef,
    isAtBottom,
    showScrollButton: !isAtBottom,
    scrollToBottom,
    handleScroll,
  };
}
