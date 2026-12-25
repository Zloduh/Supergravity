export const SCREEN_CHANGE_DEBOUNCE_MS = 150;
export const SCREEN_CHANGE_MAX_WAIT_MS = 200;
export const SCREEN_CHANGE_FAST_DEBOUNCE_MS = 30;
export const SCREEN_CHANGE_FAST_MAX_WAIT_MS = 50;

export interface ScreenChangeScheduler {
  schedule(): void;
  cancel(): void;
  setFastMode(enabled: boolean): void;
  isFastMode(): boolean;
}

export interface ScreenChangeSchedulerOptions {
  debounceMs?: number;
  maxWaitMs?: number;
  fastDebounceMs?: number;
  fastMaxWaitMs?: number;
  now?: () => number;
  setTimer?: (callback: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  clearTimer?: (handle: ReturnType<typeof setTimeout>) => void;
}

/**
 * Coalesces bursts of terminal output with a trailing debounce while enforcing
 * a hard `maxWaitMs` upper bound from the first pending update so fast-redrawing
 * TUIs (spinners, live dashboards, streaming logs, games) never starve
 * screen-change notifications. When an active waiter enables fast mode, the
 * debounce tightens to 30ms/50ms for low-latency real-time control.
 */
export function createScreenChangeScheduler(
  onFlush: () => void,
  options: ScreenChangeSchedulerOptions = {}
): ScreenChangeScheduler {
  const normalDebounceMs = Math.max(0, options.debounceMs ?? SCREEN_CHANGE_DEBOUNCE_MS);
  const normalMaxWaitMs = Math.max(normalDebounceMs, options.maxWaitMs ?? SCREEN_CHANGE_MAX_WAIT_MS);
  const fastDebounceMs = Math.max(0, options.fastDebounceMs ?? SCREEN_CHANGE_FAST_DEBOUNCE_MS);
  const fastMaxWaitMs = Math.max(fastDebounceMs, options.fastMaxWaitMs ?? SCREEN_CHANGE_FAST_MAX_WAIT_MS);
  const now = options.now ?? (() => Date.now());
  const setTimer = options.setTimer ?? ((cb, delay) => setTimeout(cb, delay));
  const clearTimer = options.clearTimer ?? ((handle) => clearTimeout(handle));

  let fastMode = false;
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
    const debounceMs = fastMode ? fastDebounceMs : normalDebounceMs;
    const maxWaitMs = fastMode ? fastMaxWaitMs : normalMaxWaitMs;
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

  const setFastMode = (enabled: boolean) => {
    if (fastMode === enabled) return;
    fastMode = enabled;
    // If a change is already pending and fast mode just turned on, re-arm with
    // the shorter delay immediately rather than waiting out the 150ms timer.
    if (enabled && timer !== null) {
      schedule();
    }
  };

  const isFastMode = () => fastMode;

  return { schedule, cancel, setFastMode, isFastMode };
}
