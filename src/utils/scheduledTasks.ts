import type { ScheduledTaskConfig } from '../types/config';

export function scheduledTaskName(
  task: Pick<ScheduledTaskConfig, 'name' | 'prompt'>
): string {
  if (!task.name || (task.prompt.length > task.name.length && task.prompt.startsWith(task.name))) {
    return task.prompt || task.name;
  }
  return task.name;
}

export function scheduledTaskStatus(
  task: Pick<
    ScheduledTaskConfig,
    'enabled' | 'fired_at' | 'expired_at' | 'cron_expression' | 'duration_seconds'
  >
): string {
  if (task.fired_at) return 'Fired';
  if (task.expired_at) return 'Expired';
  if (!task.enabled) return 'Disabled';
  return task.cron_expression || `${task.duration_seconds ?? 60}s`;
}
