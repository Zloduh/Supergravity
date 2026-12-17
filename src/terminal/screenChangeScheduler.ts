export const SCREEN_CHANGE_DEBOUNCE_MS = 150;
export const SCREEN_CHANGE_MAX_WAIT_MS = 200;

export interface ScreenChangeScheduler {
  schedule(): void;
  cancel(): void;
}

export interface ScreenChangeSchedulerOptions {
  debounceMs?: number;
  maxWaitMs?: number;
  now?: () => number;
  setTimer?: (callback: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  clearTimer?: (handle: ReturnType<typeof setTimeout>) => void;
}

/**
 * Coalesces bursts of terminal output with a trailing debounce while enforcing
 * a hard `maxWaitMs` upper bound from the first pending update so fast-redrawing
 * TUIs (spinners, live dashboards, streaming logs, games) never starve
 * screen-change notifications.
 */
export function createScreenChangeScheduler(
  onFlush: () => void,
  options: ScreenChangeSchedulerOptions = {}
): ScreenChangeScheduler {
  const debounceMs = Math.max(0, options.debounceMs ?? SCREEN_CHANGE_DEBOUNCE_MS);
  const maxWaitMs = Math.max(debounceMs, options.maxWaitMs ?? SCREEN_CHANGE_MAX_WAIT_MS);
  const now = options.now ?? (() => Date.now());
  const setTimer = options.setTimer ?? ((cb, delay) => setTimeout(cb, delay));
  const clearTimer = options.clearTimer ?? ((handle) => clearTimeout(handle));

  let timer: ReturnType<typeof setTimeout> | null = null;
  let firstPendingAt: number | null = null;

  const cancel = () => {
    if (timer !== null) {
      clearTimer(timer);
      timer = null;
    }
    firstPendingAt = null;
  };

  const schedule = () => {
    const current = now();
    if (firstPendingAt === null) {
      firstPendingAt = current;
    }
    const elapsed = Math.max(0, current - firstPendingAt);
    const remainingMaxWait = Math.max(0, maxWaitMs - elapsed);
    const delay = Math.min(debounceMs, remainingMaxWait);

    if (timer !== null) {
      clearTimer(timer);
    }
    timer = setTimer(() => {
      timer = null;
      firstPendingAt = null;
      onFlush();
    }, delay);
  };

  return { schedule, cancel };
}
