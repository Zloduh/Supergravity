import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

const {
  buildTerminalScreenSnapshot,
  buildTerminalSelectionSnapshot,
} = await import('../../src/terminal/screenSnapshot.ts');
const {
  createScreenChangeScheduler,
} = await import('../../src/terminal/screenChangeScheduler.ts');
const {
  ansi256ToHex,
  resolveCellColorHex,
  computeTerminalCanvasMetrics,
  drawBlockElementGlyph,
  TERMINAL_IMAGE_MAX_WIDTH,
  TERMINAL_IMAGE_MAX_HEIGHT,
  trimEmptyCaptureBounds,
} = await import('../../src/terminal/screenImage.ts');

describe('terminal screen snapshots', () => {
  it('reads the active buffer even when the xterm DOM renderer is not open', () => {
    const requestedRows: number[] = [];
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-1',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 3,
        cols: 10,
        buffer: {
          active: {
            viewportY: 7,
            cursorX: 4,
            cursorY: 2,
            type: 'alternate',
            getLine(index) {
              requestedRows.push(index);
              const rows = new Map([
                [7, 'top  '],
                [8, 'row 2'],
              ]);
              const text = rows.get(index);
              return text === undefined
                ? undefined
                : { translateToString: (trimRight?: boolean) => {
                    assert.equal(trimRight, false);
                    return text;
                  } };
            },
          },
        },
        getSelection: () => 'selected text',
      },
      false
    );

    assert.equal(snapshot.status, 'available');
    assert.equal(snapshot.viewport_text, 'top  \nrow 2\n');
    assert.equal(snapshot.active_buffer, 'alternate');
    assert.deepEqual(requestedRows, [7, 8, 9]);
    assert.equal(snapshot.cursor_x, 4);
    assert.equal(snapshot.cursor_y, 2);
    assert.equal(snapshot.selection, 'selected text');
  });

  it('caps snapshots on Unicode character boundaries and rejects truncated history', () => {
    const source = {
      rows: 1,
      cols: 8,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'normal',
          getLine: () => ({
            translateToString: () => 'A😀B',
          }),
        },
      },
      getSelection: () => '',
    };
    const request = {
      request_id: 'request-2',
      conversation_id: 'conversation-a',
      terminal_id: 'terminal-a',
      request_type: 'screen' as const,
      max_chars: 2,
    };
    const bounded = buildTerminalScreenSnapshot(request, source, false);
    assert.equal(bounded.viewport_text, 'A😀');
    assert.equal(bounded.truncated, true);

    const unavailable = buildTerminalScreenSnapshot(request, source, true);
    assert.equal(unavailable.status, 'unavailable');
    assert.equal(unavailable.viewport_text, '');
  });

  it('extracts per-line foreground colors when getCell is available', () => {
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-colors',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 2,
        cols: 5,
        buffer: {
          active: {
            viewportY: 0,
            cursorX: 0,
            cursorY: 0,
            type: 'normal',
            getLine(index) {
              if (index === 0) {
                return {
                  translateToString: () => 'hello',
                  getCell(col) {
                    if (col < 5) {
                      return { getFgColor: () => 34, isFgDefault: () => false };
                    }
                    return undefined;
                  },
                };
              }
              return {
                translateToString: () => 'plain',
                getCell: () => ({ getFgColor: () => 0, isFgDefault: () => true }),
              };
            },
          },
        },
        getSelection: () => '',
      },
      false
    );
    assert.equal(snapshot.viewport_colors.length, 2);
    assert.equal(snapshot.viewport_colors[0], '34');
    assert.equal(snapshot.viewport_colors[1], '');
  });

  it('returns the current selection or an empty result without reusing stale text', () => {
    const request = {
      request_id: 'request-3',
      conversation_id: 'conversation-a',
      terminal_id: 'terminal-a',
      request_type: 'selection' as const,
      max_chars: 2,
    };
    const source = {
      rows: 1,
      cols: 8,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'normal',
          getLine: () => undefined,
        },
      },
      getSelection: () => 'A😀B',
    };
    const selected = buildTerminalSelectionSnapshot(request, source, false);
    assert.equal(selected.status, 'available');
    assert.equal(selected.bridge_reached, true);
    assert.equal(selected.selection, 'A😀');
    assert.equal(selected.has_selection, true);
    assert.equal(selected.truncated, true);

    const empty = buildTerminalSelectionSnapshot(
      request,
      { ...source, getSelection: () => '' },
      false
    );
    assert.equal(empty.status, 'available');
    assert.equal(empty.bridge_reached, true);
    assert.equal(empty.selection, '');
    assert.equal(empty.has_selection, false);

    const unavailable = buildTerminalSelectionSnapshot(request, null, false);
    assert.equal(unavailable.status, 'unavailable');
    assert.equal(unavailable.bridge_reached, false);
    assert.equal(unavailable.selection, null);
    assert.equal(unavailable.has_selection, null);
  });

  it('captures xterm terminal input modes on screen snapshots', () => {
    const snapshot = buildTerminalScreenSnapshot(
      {
        request_id: 'request-modes',
        conversation_id: 'conversation-a',
        terminal_id: 'terminal-a',
        request_type: 'screen',
        max_chars: 100,
      },
      {
        rows: 1,
        cols: 10,
        buffer: {
          active: {
            viewportY: 0,
            cursorX: 0,
            cursorY: 0,
            type: 'alternate',
            getLine: () => ({ translateToString: () => 'curses app' }),
          },
        },
        modes: {
          applicationCursorKeysMode: true,
          applicationKeypadMode: true,
          bracketedPasteMode: true,
          mouseTrackingMode: 'vt200',
        },
        getSelection: () => '',
      },
      false
    );
    assert.deepEqual(snapshot.modes, {
      application_cursor_keys: true,
      application_keypad: true,
      bracketed_paste: true,
      alternate_buffer: true,
      mouse_tracking: 'vt200',
    });
  });
});

describe('screen change scheduler (debounce + maxWait)', () => {
  function createFakeClock() {
    let nowMs = 0;
    let nextId = 1;
    const timers = new Map<number, { at: number; cb: () => void }>();

    const setTimer = (cb: () => void, delayMs: number) => {
      const id = nextId++;
      timers.set(id, { at: nowMs + delayMs, cb });
      return id as unknown as ReturnType<typeof setTimeout>;
    };
    const clearTimer = (handle: ReturnType<typeof setTimeout>) => {
      timers.delete(handle as unknown as number);
    };
    const advanceTo = (targetMs: number) => {
      while (true) {
        let earliestId: number | null = null;
        let earliestAt = Infinity;
        for (const [id, entry] of timers.entries()) {
          if (entry.at <= targetMs && entry.at < earliestAt) {
            earliestAt = entry.at;
            earliestId = id;
          }
        }
        if (earliestId === null) break;
        const entry = timers.get(earliestId)!;
        timers.delete(earliestId);
        nowMs = entry.at;
        entry.cb();
      }
      nowMs = targetMs;
    };

    return { now: () => nowMs, setTimer, clearTimer, advanceTo };
  }

  it('coalesces a short output burst into a single trailing flush', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    scheduler.schedule();
    clock.advanceTo(10);
    scheduler.schedule();
    clock.advanceTo(20);
    scheduler.schedule();
    clock.advanceTo(500);

    assert.deepEqual(flushes, [170]);
  });

  it('does not starve when a TUI redraws faster than the trailing debounce', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    // Simulate a 100ms-per-tick TUI (faster than 150ms trailing debounce).
    for (let t = 0; t <= 500; t += 100) {
      clock.advanceTo(t);
      scheduler.schedule();
    }
    clock.advanceTo(800);

    assert.ok(
      flushes.length >= 3,
      `expected periodic flushes under 100ms redraws, got ${JSON.stringify(flushes)}`
    );
    assert.equal(flushes[0], 200);
  });

  it('cancel clears pending timers and resets the maxWait window', () => {
    const clock = createFakeClock();
    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(
      () => flushes.push(clock.now()),
      {
        debounceMs: 150,
        maxWaitMs: 200,
        now: clock.now,
        setTimer: clock.setTimer,
        clearTimer: clock.clearTimer,
      }
    );

    scheduler.schedule();
    clock.advanceTo(100);
    scheduler.cancel();
    clock.advanceTo(500);
    assert.deepEqual(flushes, []);
  });
});

describe('compact diff, indexed rows, and canvas image helpers', () => {
  it('computes changed_rows diff when SinceFingerprint matches cache and invalidates on resize or miss', () => {
    const cache = new Map<string, { rows: number; cols: number; lines: string[] }>();
    const lines = ['HEADER   ', 'row 1    ', 'row 2    '];
    const makeSource = (currentLines: string[], cols = 9) => ({
      rows: currentLines.length,
      cols,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 1,
          type: 'normal',
          getLine(idx: number) {
            return { translateToString: () => currentLines[idx] ?? '' };
          },
        },
      },
      getSelection: () => '',
    });

    const first = buildTerminalScreenSnapshot(
      {
        request_id: 'r1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        include_row_numbers: true,
      },
      makeSource(lines),
      false,
      cache
    );
    assert.equal(first.diff_applied, false);
    assert.ok(first.fingerprint);
    assert.equal(first.viewport_text, '00: HEADER\n01: row 1\n02: row 2');

    // Mutate only row 1 and request diff since first.fingerprint.
    const second = buildTerminalScreenSnapshot(
      {
        request_id: 'r2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: first.fingerprint,
      },
      makeSource(['HEADER   ', 'row 1 NEW', 'row 2    ']),
      false,
      cache
    );
    assert.equal(second.diff_applied, true);
    assert.deepEqual(second.changed_rows, [{ row: 1, text: 'row 1 NEW' }]);
    assert.equal(second.viewport_text, '01: row 1 NEW');

    // Horizontal-only resize (same rows, new cols) forces full snapshot instead of stale diff.
    const resized = buildTerminalScreenSnapshot(
      {
        request_id: 'r2b',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: first.fingerprint,
        trim_trailing_spaces: true,
      },
      makeSource(['HEADER      ', 'row 1 NEW   ', 'row 2       '], 12),
      false,
      cache
    );
    assert.equal(resized.diff_applied, false);
    assert.equal(resized.cols, 12);
    assert.deepEqual(resized.changed_rows, []);
    assert.equal(resized.viewport_text, 'HEADER\nrow 1 NEW\nrow 2');

    // Unknown fingerprint falls back honestly to full snapshot.
    const miss = buildTerminalScreenSnapshot(
      {
        request_id: 'r3',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 1000,
        since_fingerprint: 'stale-fp',
        trim_trailing_spaces: true,
      },
      makeSource(['HEADER   ', 'row 1 NEW', 'row 2    ']),
      false,
      cache
    );
    assert.equal(miss.diff_applied, false);
    assert.deepEqual(miss.changed_rows, []);
    assert.equal(miss.viewport_text, 'HEADER\nrow 1 NEW\nrow 2');
  });

  it('decodes ANSI 16/256/RGB colors and scales ultrawide/tall canvas metrics without clipping', () => {
    assert.equal(ansi256ToHex(1), '#ef4444');
    assert.equal(ansi256ToHex(196), '#ff0000');
    assert.equal(ansi256ToHex(232), '#080808');
    assert.equal(resolveCellColorHex(0x112233, false, true, '#000000'), '#112233');
    assert.equal(resolveCellColorHex(1, true, false, '#abcdef'), '#abcdef');

    const noRuler = computeTerminalCanvasMetrics(80, 24, false);
    const withRuler = computeTerminalCanvasMetrics(80, 24, true);
    assert.equal(noRuler.gutterLeft, 0);
    assert.ok(withRuler.width > noRuler.width);
    assert.ok(withRuler.height > noRuler.height);

    // Ultrawide + tall terminal scales cell dimensions so every col and row fits inside the
    // empirically tuned VLM OCR cap (1288x952, 28px-patch aligned) without clipping.
    const huge = computeTerminalCanvasMetrics(350, 120, true);
    assert.ok(huge.width <= TERMINAL_IMAGE_MAX_WIDTH);
    assert.ok(huge.height <= TERMINAL_IMAGE_MAX_HEIGHT);
    assert.equal(TERMINAL_IMAGE_MAX_WIDTH % 28, 0);
    assert.equal(TERMINAL_IMAGE_MAX_HEIGHT % 28, 0);
    assert.ok(huge.padX * 2 + huge.gutterLeft + 350 * huge.cellWidth <= huge.width + 1);
    assert.ok(huge.padY * 2 + huge.gutterTop + 120 * huge.cellHeight <= huge.height + 1);
  });

  it('auto-trims empty margins on uncropped captures while preserving explicit crop bounds', () => {
    const rows = 68;
    const cols = 237;
    // Simulate a 237x68 terminal with k9s content only in rows 0..23, cols 0..104.
    const source = {
      rows,
      cols,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 10,
          cursorY: 23,
          type: 'alternate' as const,
          getLine(idx: number) {
            const text =
              idx <= 23 ? `${'x'.repeat(105)}`.padEnd(cols, ' ') : ' '.repeat(cols);
            return {
              translateToString: () => text,
              getCell(col: number) {
                const ch = text[col] ?? ' ';
                return {
                  getChars: () => ch,
                  getWidth: () => 1,
                  getFgColor: () => 7,
                  isFgDefault: () => true,
                  isBgDefault: () => true,
                  isInverse: () => 0,
                };
              },
            };
          },
        },
      },
      getSelection: () => '',
    };

    const fullRegion = {
      rowStart: 0,
      rowEnd: rows - 1,
      colStart: 0,
      colEnd: cols - 1,
      isCropped: false,
      regionKey: `0:${rows - 1}:0:${cols - 1}`,
    };

    const trimmed = trimEmptyCaptureBounds(source, fullRegion, false);
    assert.equal(trimmed.rowStart, 0);
    assert.equal(trimmed.colStart, 0);
    assert.equal(trimmed.rowEnd, 24);
    assert.equal(trimmed.colEnd, 105);

    // Explicit crops must never be altered by auto-trim.
    const explicit = trimEmptyCaptureBounds(source, fullRegion, true);
    assert.deepEqual(explicit, fullRegion);

    // Trimmed k9s capture fits in far fewer pixels/patches than a full 237x68 capture.
    const trimmedMetrics = computeTerminalCanvasMetrics(
      trimmed.colEnd - trimmed.colStart + 1,
      trimmed.rowEnd - trimmed.rowStart + 1,
      true
    );
    assert.ok(trimmedMetrics.width < 900);
    assert.ok(trimmedMetrics.height < 500);
  });

  it('detects inverse and distinct-bg TUI selection bars while ignoring uniform canvas backgrounds', () => {
    const rows = [
      'Context: dev  <d> Describe <:> Cmd',
      'NAME         READY  STATUS',
      'web-6c8f     1/1    Running',
      'api-7f9b     1/1    Running',
      'worker-1a2b  1/1    Running',
      ':hpa',
    ];
    // Simulate a dark-themed TUI (all rows share bg=234) where row 3 is selected
    // with a distinct cyan highlight bar (bg=38) and row 5 is an inverse prompt.
    const source = {
      rows: rows.length,
      cols: 40,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 4,
          cursorY: 5,
          type: 'alternate',
          getLine(idx: number) {
            const text = (rows[idx] ?? '').padEnd(40, ' ');
            return {
              translateToString: () => text,
              getCell(col: number) {
                const isSelectedRow = idx === 3;
                const isInverseRow = idx === 5 && col < 4;
                return {
                  getFgColor: () => 7,
                  isFgDefault: () => false,
                  getBgColor: () => (isSelectedRow ? 38 : 234),
                  isBgDefault: () => false,
                  isBgRGB: () => false,
                  isInverse: () => (isInverseRow ? 1 : 0),
                };
              },
            };
          },
        },
      },
      getSelection: () => '',
    };

    const cache = new Map();
    const snap = buildTerminalScreenSnapshot(
      {
        request_id: 'r-k9s',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 16000,
        include_row_numbers: true,
      },
      source,
      false,
      cache
    );

    assert.equal(snap.cursor_line, ':hpa');
    assert.deepEqual(snap.highlighted_rows, [
      { row: 3, text: 'api-7f9b     1/1    Running', style: 'bg' },
      { row: 5, text: ':hpa', style: 'inverse' },
    ]);

    // Subsequent diff frame reports elapsed_ms and omits viewport_colors.
    const snap2 = buildTerminalScreenSnapshot(
      {
        request_id: 'r-k9s-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 16000,
        since_fingerprint: snap.fingerprint,
      },
      source,
      false,
      cache
    );
    assert.equal(snap2.diff_applied, true);
    assert.equal(typeof snap2.elapsed_ms, 'number');
    assert.deepEqual(snap2.viewport_colors, []);
  });

  it('slices region bounds (row/col) on wide terminals and emits changed_cells with fg colors and tick cadence', () => {
    const cache = new Map();
    const makeWideSource = (snakeCol: number) => ({
      rows: 10,
      cols: 237,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: snakeCol,
          cursorY: 4,
          type: 'alternate',
          getLine(idx: number) {
            const arr = Array(237).fill(' ');
            arr[0] = '│';
            arr[236] = '│';
            if (idx === 4) {
              arr[snakeCol] = '@';
              arr[20] = '●';
            }
            const text = arr.join('');
            return {
              translateToString: () => text,
              getCell(col: number) {
                const ch = arr[col] ?? ' ';
                const isHead = idx === 4 && col === snakeCol;
                return {
                  getChars: () => ch,
                  getFgColor: () => (isHead ? 2 : 7),
                  isFgDefault: () => !isHead,
                };
              },
            };
          },
        },
      },
      getSelection: () => '',
    });

    const first = buildTerminalScreenSnapshot(
      {
        request_id: 'r-reg-1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        include_row_numbers: true,
        row_start: 3,
        row_end: 5,
        col_start: 10,
        col_end: 25,
      },
      makeWideSource(14),
      false,
      cache,
      { changeTimestamps: [1000, 1800, 2600], changeSeq: 10 }
    );
    assert.equal(first.truncated, false);
    assert.equal(first.diff_applied, false);
    assert.equal(first.viewport_text, '03: \n04:     @     ●\n05: ');
    assert.deepEqual(first.region, {
      row_start: 3,
      row_end: 5,
      col_start: 10,
      col_end: 25,
    });
    assert.equal(first.estimated_tick_ms, 800);
    assert.equal(first.changes_since_last_read, null);

    // Real cadence timestamps (800ms) win over poll interval (e.g. 2500ms).
    const cached = cache.get(first.fingerprint!);
    cached.capturedAtMs = Date.now() - 2500;

    const second = buildTerminalScreenSnapshot(
      {
        request_id: 'r-reg-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        since_fingerprint: first.fingerprint,
        row_start: 3,
        row_end: 5,
        col_start: 10,
        col_end: 25,
      },
      makeWideSource(15),
      false,
      cache,
      { changeTimestamps: [1000, 1800, 2600, 3400, 4200], changeSeq: 13 }
    );
    assert.equal(second.diff_applied, true);
    assert.deepEqual(second.changed_rows, [{ row: 4, text: '     @    ●' }]);
    assert.deepEqual(second.changed_cells, [
      { row: 4, col: 14, text: ' ' },
      { row: 4, col: 15, text: '@', fg: 2 },
    ]);
    assert.equal(second.estimated_tick_ms, 800);
    assert.equal(second.changes_since_last_read, 3);
    assert.deepEqual(second.region, {
      row_start: 3,
      row_end: 5,
      col_start: 10,
      col_end: 25,
    });
  });

  it('tightens screen-change scheduler debounce when fast mode is enabled', () => {
    let nowMs = 0;
    let nextId = 1;
    const timers = new Map<number, { at: number; cb: () => void }>();
    const setTimer = (cb: () => void, delayMs: number) => {
      const id = nextId++;
      timers.set(id, { at: nowMs + delayMs, cb });
      return id as unknown as ReturnType<typeof setTimeout>;
    };
    const clearTimer = (handle: ReturnType<typeof setTimeout>) => {
      timers.delete(handle as unknown as number);
    };
    const advanceTo = (targetMs: number) => {
      while (true) {
        let earliestId: number | null = null;
        let earliestAt = Infinity;
        for (const [id, entry] of timers.entries()) {
          if (entry.at <= targetMs && entry.at < earliestAt) {
            earliestAt = entry.at;
            earliestId = id;
          }
        }
        if (earliestId === null) break;
        const entry = timers.get(earliestId)!;
        timers.delete(earliestId);
        nowMs = entry.at;
        entry.cb();
      }
      nowMs = targetMs;
    };

    const flushes: number[] = [];
    const scheduler = createScreenChangeScheduler(() => flushes.push(nowMs), {
      debounceMs: 150,
      maxWaitMs: 200,
      fastDebounceMs: 30,
      fastMaxWaitMs: 50,
      now: () => nowMs,
      setTimer,
      clearTimer,
    });

    assert.equal(scheduler.isFastMode(), false);
    scheduler.schedule();
    // Turning fast mode on while a 150ms timer is pending re-arms to 30ms immediately.
    advanceTo(10);
    scheduler.setFastMode(true);
    assert.equal(scheduler.isFastMode(), true);
    advanceTo(50);
    assert.deepEqual(flushes, [40]);

    // Continuous ticks in fast mode flush at fastMaxWaitMs (50ms).
    scheduler.schedule();
    advanceTo(70);
    scheduler.schedule();
    advanceTo(90);
    scheduler.schedule();
    advanceTo(110);
    assert.deepEqual(flushes, [40, 100]);
  });

  it('draws all 32 Unicode block elements U+2580-259F geometrically and passes through non-blocks', () => {
    const rects: Array<{ x: number; y: number; w: number; h: number; alpha: number }> = [];
    const fakeCtx = {
      fillStyle: '',
      globalAlpha: 1,
      _stack: [] as number[],
      save() {
        this._stack.push(this.globalAlpha);
      },
      restore() {
        this.globalAlpha = this._stack.pop() ?? 1;
      },
      fillRect(x: number, y: number, w: number, h: number) {
        rects.push({ x, y, w, h, alpha: this.globalAlpha });
      },
    };

    for (let cp = 0x2580; cp <= 0x259f; cp += 1) {
      const before = rects.length;
      const drawn = drawBlockElementGlyph(
        fakeCtx as unknown as CanvasRenderingContext2D,
        String.fromCharCode(cp),
        10,
        20,
        8,
        16,
        '#f97316'
      );
      assert.equal(drawn, true, `expected U+${cp.toString(16)} to draw geometrically`);
      assert.ok(rects.length > before, `expected fillRect for U+${cp.toString(16)}`);
    }

    assert.equal(
      drawBlockElementGlyph(
        fakeCtx as unknown as CanvasRenderingContext2D,
        'A',
        10,
        20,
        8,
        16,
        '#ffffff'
      ),
      false
    );
  });

  it('skip_cache preserves prior SinceFingerprint entries and distinct cropped regions do not collide', () => {
    const cache = new Map();
    const blankSource = {
      rows: 10,
      cols: 20,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'alternate',
          getLine: () => ({ translateToString: () => ' '.repeat(20) }),
        },
      },
      getSelection: () => '',
    };

    const topSlice = buildTerminalScreenSnapshot(
      {
        request_id: 'r-top',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        row_start: 0,
        row_end: 2,
        col_start: 0,
        col_end: 5,
      },
      blankSource,
      false,
      cache
    );
    const botSlice = buildTerminalScreenSnapshot(
      {
        request_id: 'r-bot',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        row_start: 5,
        row_end: 7,
        col_start: 0,
        col_end: 5,
      },
      blankSource,
      false,
      cache
    );
    assert.notEqual(topSlice.fingerprint, botSlice.fingerprint);
    assert.equal(cache.size, 2);

    // 25 internal WaitUntil probes with skip_cache=true must not evict cached entries.
    for (let i = 0; i < 25; i += 1) {
      buildTerminalScreenSnapshot(
        {
          request_id: `probe-${i}`,
          conversation_id: 'c1',
          terminal_id: 't1',
          request_type: 'screen',
          max_chars: 4000,
          row_start: i % 8,
          row_end: (i % 8) + 1,
          col_start: 0,
          col_end: 5,
          skip_cache: true,
        },
        blankSource,
        false,
        cache
      );
    }
    assert.equal(cache.size, 2);
    assert.ok(cache.has(topSlice.fingerprint!));
    assert.ok(cache.has(botSlice.fingerprint!));
  });

  it('locates exact 0-based (row, col, text, fg) matches via Find regex and literal fallback', () => {
    const source = {
      rows: 10,
      cols: 40,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'alternate',
          getLine(idx: number) {
            const arr = Array(40).fill(' ');
            if (idx === 3) {
              arr[12] = '@';
              arr[28] = '*';
            }
            if (idx === 6) {
              arr[15] = '[';
              arr[16] = 'O';
              arr[17] = 'K';
              arr[18] = ']';
            }
            const text = arr.join('');
            return {
              translateToString: () => text,
              getCell(col: number) {
                const ch = arr[col] ?? ' ';
                const fg = ch === '@' ? 3 : ch === '*' ? 1 : 0;
                return {
                  getChars: () => ch,
                  getFgColor: () => fg,
                  isFgDefault: () => fg === 0,
                };
              },
            };
          },
        },
      },
      getSelection: () => '',
    };

    const snap = buildTerminalScreenSnapshot(
      {
        request_id: 'r-find-1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        row_start: 2,
        row_end: 8,
        col_start: 10,
        col_end: 35,
        find_pattern: '[@*]|\\[OK\\]',
      },
      source,
      false
    );
    assert.deepEqual(snap.found_cells, [
      { row: 3, col: 12, text: '@', fg: 3 },
      { row: 3, col: 28, text: '*', fg: 1 },
      { row: 6, col: 15, text: '[OK]' },
    ]);

    // Invalid regex falls back cleanly to literal match.
    const lit = buildTerminalScreenSnapshot(
      {
        request_id: 'r-find-lit',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 4000,
        find_pattern: '[OK',
      },
      source,
      false
    );
    assert.deepEqual(lit.found_cells, [{ row: 6, col: 15, text: '[OK' }]);
  });

  it('pixel-snaps geometric block rects on fractional cell sizes', () => {
    const rects: Array<{ x: number; y: number; w: number; h: number }> = [];
    const fakeCtx = {
      fillStyle: '',
      globalAlpha: 1,
      save() {},
      restore() {},
      fillRect(x: number, y: number, w: number, h: number) {
        rects.push({ x, y, w, h });
      },
    };
    assert.equal(
      drawBlockElementGlyph(
        fakeCtx as unknown as CanvasRenderingContext2D,
        '█',
        10.37,
        20.62,
        7.84,
        17.33,
        '#22c55e'
      ),
      true
    );
    assert.equal(rects.length, 1);
    for (const r of rects) {
      assert.ok(Number.isInteger(r.x) && Number.isInteger(r.y));
      assert.ok(Number.isInteger(r.w) && Number.isInteger(r.h));
    }
  });

  it('filters multi-shade checkerboard canvas backgrounds and omits unchanged highlighted_rows on diffs', () => {
    const cache = new Map();
    const makeSource = (selectedRow: number, tick: number) => ({
      rows: 20,
      cols: 30,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: selectedRow,
          type: 'alternate',
          getLine: (row: number) => {
            const text =
              row === 0
                ? `TICK ${tick}`.padEnd(30, ' ')
                : `Row ${String(row).padStart(2, '0')} content`.padEnd(30, ' ');
            // Two-tone checkerboard canvas (10 even rows + 9 odd rows) plus 1 selection bar.
            const rowBg =
              row === selectedRow ? 0x2563eb : row % 2 === 0 ? 0x101820 : 0x14202b;
            return {
              translateToString: () => text,
              getCell: (col: number) => ({
                getChars: () => text[col] ?? ' ',
                getFgColor: () => 0xffffff,
                getBgColor: () => rowBg,
                isFgDefault: () => false,
                isBgDefault: () => false,
                isFgRGB: () => true,
                isBgRGB: () => true,
                isInverse: () => 0,
              }),
            };
          },
        },
      },
      getSelection: () => '',
    });

    const first = buildTerminalScreenSnapshot(
      {
        request_id: 'r-check-1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
      },
      makeSource(5, 1),
      false,
      cache
    );
    // Only the single selection bar row is reported; neither checkerboard bg floods highlighted_rows.
    assert.deepEqual(first.highlighted_rows, [
      { row: 5, text: 'Row 05 content', style: 'bg' },
    ]);

    // Diff where tick changes but selection bar stays on row 5 -> unchanged highlights omitted.
    const sameHighlightDiff = buildTerminalScreenSnapshot(
      {
        request_id: 'r-check-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
        since_fingerprint: first.fingerprint,
      },
      makeSource(5, 2),
      false,
      cache
    );
    assert.equal(sameHighlightDiff.diff_applied, true);
    assert.deepEqual(sameHighlightDiff.highlighted_rows, []);

    // Diff where selection bar moves to row 6 -> new highlighted_rows reported.
    const movedHighlightDiff = buildTerminalScreenSnapshot(
      {
        request_id: 'r-check-3',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
        since_fingerprint: sameHighlightDiff.fingerprint,
      },
      makeSource(6, 3),
      false,
      cache
    );
    assert.equal(movedHighlightDiff.diff_applied, true);
    assert.deepEqual(movedHighlightDiff.highlighted_rows, [
      { row: 6, text: 'Row 06 content', style: 'bg' },
    ]);

    // When two bars exist and only one bar's text changes on a diff, only the changed bar is emitted.
    const twoBarSource = (statusText: string) => ({
      rows: 20,
      cols: 30,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'alternate',
          getLine: (row: number) => {
            const text =
              row === 0
                ? 'STATIC HEADER'.padEnd(30, ' ')
                : row === 1
                  ? statusText.padEnd(30, ' ')
                  : `Row ${String(row).padStart(2, '0')}`.padEnd(30, ' ');
            const rowBg = row <= 1 ? 0x1e293b : 0x0f172a;
            return {
              translateToString: () => text,
              getCell: (col: number) => ({
                getChars: () => text[col] ?? ' ',
                getFgColor: () => 0xffffff,
                getBgColor: () => rowBg,
                isFgDefault: () => false,
                isBgDefault: () => false,
                isFgRGB: () => true,
                isBgRGB: () => true,
                isInverse: () => 0,
              }),
            };
          },
        },
      },
      getSelection: () => '',
    });
    const baseBars = buildTerminalScreenSnapshot(
      {
        request_id: 'r-bar-1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
      },
      twoBarSource('SCORE 100'),
      false,
      cache
    );
    assert.equal(baseBars.highlighted_rows.length, 2);

    const diffBars = buildTerminalScreenSnapshot(
      {
        request_id: 'r-bar-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
        since_fingerprint: baseBars.fingerprint,
      },
      twoBarSource('SCORE 150'),
      false,
      cache
    );
    assert.equal(diffBars.diff_applied, true);
    assert.deepEqual(diffBars.highlighted_rows, [
      { row: 1, text: 'SCORE 150', style: 'bg' },
    ]);
  });

  it('bounds changed_cells to 48 runs on large redraws while preserving changed_rows', () => {
    const cache = new Map();
    const makeGrid = (fill: string) => ({
      rows: 20,
      cols: 30,
      buffer: {
        active: {
          viewportY: 0,
          cursorX: 0,
          cursorY: 0,
          type: 'alternate',
          getLine: (row: number) => {
            // Alternating changed/unchanged columns produce 10 distinct runs per row -> 100 runs across 10 rows.
            const text =
              row < 10
                ? Array.from({ length: 10 }, () => `${fill}. `).join('')
                : ' '.repeat(30);
            return { translateToString: () => text };
          },
        },
      },
      getSelection: () => '',
    });
    const first = buildTerminalScreenSnapshot(
      {
        request_id: 'r-cap-1',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
      },
      makeGrid('A'),
      false,
      cache
    );
    const second = buildTerminalScreenSnapshot(
      {
        request_id: 'r-cap-2',
        conversation_id: 'c1',
        terminal_id: 't1',
        request_type: 'screen',
        max_chars: 8000,
        since_fingerprint: first.fingerprint,
      },
      makeGrid('B'),
      false,
      cache
    );
    assert.equal(second.diff_applied, true);
    assert.equal(second.changed_rows.length, 10);
    assert.deepEqual(second.changed_cells, []);
  });
});
