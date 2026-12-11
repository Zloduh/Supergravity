import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { scheduledTaskName, scheduledTaskStatus } from '../../src/utils/scheduledTasks.ts';

describe('scheduled tasks', () => {
  it('shows full prompts instead of legacy truncated task names', () => {
    assert.equal(
      scheduledTaskName({
        name: 'Check the Supergravity v0.1.14 relea',
        prompt: 'Check the Supergravity v0.1.14 release workflow',
      }),
      'Check the Supergravity v0.1.14 release workflow'
    );
    assert.equal(
      scheduledTaskName({ name: 'Morning check', prompt: 'Run full tests' }),
      'Morning check'
    );
  });

  it('shows completed one-shot timers distinctly from active and disabled schedules', () => {
    assert.equal(
      scheduledTaskStatus({
        enabled: false,
        fired_at: '2026-12-11T12:07:00Z',
        expired_at: null,
        cron_expression: null,
        duration_seconds: 420,
      }),
      'Fired'
    );
    assert.equal(
      scheduledTaskStatus({
        enabled: false,
        fired_at: null,
        expired_at: null,
        cron_expression: null,
        duration_seconds: 420,
      }),
      'Disabled'
    );
    assert.equal(
      scheduledTaskStatus({
        enabled: true,
        fired_at: null,
        expired_at: null,
        cron_expression: null,
        duration_seconds: 420,
      }),
      '420s'
    );
    assert.equal(
      scheduledTaskStatus({
        enabled: false,
        fired_at: null,
        expired_at: '2026-12-11T12:07:00Z',
        cron_expression: null,
        duration_seconds: 420,
      }),
      'Expired'
    );
  });
});
