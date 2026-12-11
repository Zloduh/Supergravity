import { cn } from '../utils/cn';

const HISTORY_LIMIT = 12;

export function TokenSpeedHistory({
  history,
  currentSpeed,
  isStreaming,
}: {
  history: readonly number[];
  currentSpeed: number;
  isStreaming: boolean;
}) {
  const completed = history
    .filter((speed) => Number.isFinite(speed) && speed > 0)
    .slice(-HISTORY_LIMIT);
  const latestCompleted = completed[completed.length - 1];
  const previousCompleted = completed[completed.length - 2];
  const hasLiveSpeed =
    isStreaming && Number.isFinite(currentSpeed) && currentSpeed > 0;
  const current = hasLiveSpeed
    ? currentSpeed
    : latestCompleted ?? (Number.isFinite(currentSpeed) && currentSpeed > 0 ? currentSpeed : 0);
  const previous = hasLiveSpeed ? latestCompleted : previousCompleted;
  const samples = hasLiveSpeed
    ? [...completed, currentSpeed].slice(-HISTORY_LIMIT)
    : completed.length > 0
      ? completed
      : current > 0
        ? [current]
        : [];
  const completedSamples = hasLiveSpeed ? samples.length - 1 : samples.length;
  const firstCompletedResponse = Math.max(0, completed.length - completedSamples);
  const maximum = samples.length > 0 ? Math.max(...samples) : 0;
  const average =
    samples.length > 0
      ? samples.reduce((total, speed) => total + speed, 0) / samples.length
      : 0;
  const delta = previous && current > 0 ? current - previous : null;
  const deltaPercent = delta !== null && previous ? (delta / previous) * 100 : null;

  return (
    <div aria-label="Response token speed" className="space-y-1">
      <div className="flex items-baseline justify-between gap-1">
        <div>
          <div className="font-mono text-lg font-semibold leading-5 tabular-nums text-gray-100">
            {current > 0 ? current.toFixed(1) : '—'}
          </div>
          <div className="text-[9px] text-gray-500">tok/s</div>
        </div>
        <span
          className={cn(
            'font-mono text-[10px] tabular-nums',
            delta === null
              ? 'text-gray-500'
              : delta > 0
                ? 'text-emerald-400'
                : delta < 0
                  ? 'text-rose-400'
                  : 'text-gray-400'
          )}
          title={
            delta === null
              ? 'No previous response to compare'
              : `Change from previous response: ${delta.toFixed(1)} tok/s (${deltaPercent?.toFixed(0)}%)`
          }
        >
          {delta === null
            ? '—'
            : `${delta > 0 ? '↑' : delta < 0 ? '↓' : '↔'} ${delta > 0 ? '+' : ''}${delta.toFixed(1)} (${deltaPercent?.toFixed(0)}%)`}
        </span>
      </div>

      <div
        role="img"
        aria-label="Recent response speed history"
        className="relative flex h-9 items-end gap-1 overflow-hidden"
      >
        {samples.map((speed, index) => {
          const isLatest = index === samples.length - 1;
          const responseNumber = isLatest && hasLiveSpeed
            ? completed.length + 1
            : firstCompletedResponse + index + 1;
          return (
            <div
              key={`${responseNumber}-${index}`}
              role="listitem"
              aria-label={`Response ${responseNumber}: ${speed.toFixed(1)} tok/s`}
              title={`Response ${responseNumber}: ${speed.toFixed(1)} tok/s`}
              className={cn(
                'relative z-0 min-w-0 flex-1 rounded-t-sm transition-[height] duration-300',
                isLatest ? 'bg-blue-400' : 'bg-gray-600'
              )}
              style={{ height: `${(speed / maximum) * 100}%` }}
            />
          );
        })}
        {maximum > 0 && (
          <div
            aria-hidden="true"
            className="absolute left-0 right-0 z-10 border-t border-dashed border-amber-400/80"
            style={{ bottom: `${(average / maximum) * 100}%` }}
          />
        )}
        {samples.length === 0 && (
          <span className="self-center text-[9px] text-gray-500">
            No completed responses yet
          </span>
        )}
      </div>

      <div className="flex justify-between font-mono text-[9px] text-gray-500">
        <span>{maximum > 0 ? `max ${maximum.toFixed(1)}` : 'max —'}</span>
        <span>{average > 0 ? `avg ${average.toFixed(1)}` : 'avg —'}</span>
      </div>
      <div className="flex justify-between text-[9px] text-gray-500">
        <span>Oldest</span>
        <span>Latest</span>
      </div>
    </div>
  );
}
