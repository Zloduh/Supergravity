import type {
  TerminalChangedCell,
  TerminalChangedRow,
  TerminalHighlightedRow,
  TerminalImageSnapshot,
  TerminalModes,
  TerminalSelectionSnapshot,
  TerminalScreenSnapshot,
  TerminalDraftWritebackResult,
  TerminalStateRequestEvent,
  TerminalStateResponse,
} from '../types';

export interface TerminalScreenCell {
  getChars?(): string;
  getWidth?(): number;
  getFgColor(): number;
  getBgColor?(): number;
  isFgDefault(): boolean;
  isBgDefault?(): boolean;
  isFgRGB?(): boolean;
  isBgRGB?(): boolean;
  isFgPalette?(): boolean;
  isBgPalette?(): boolean;
  isBold?(): number;
  isInverse?(): number;
  isDim?(): number;
  isUnderline?(): number;
}

interface TerminalScreenLine {
  translateToString(trimRight?: boolean): string;
  getCell?(x: number): TerminalScreenCell | undefined;
}

interface TerminalScreenBuffer {
  viewportY: number;
  cursorX: number;
  cursorY: number;
  type: string;
  getLine(index: number): TerminalScreenLine | undefined;
}

interface TerminalScreenModes {
  readonly applicationCursorKeysMode: boolean;
  readonly applicationKeypadMode: boolean;
  readonly bracketedPasteMode: boolean;
  readonly mouseTrackingMode: 'none' | 'x10' | 'vt200' | 'drag' | 'any';
}

export interface TerminalScreenSource {
  cols: number;
  rows: number;
  buffer: { active: TerminalScreenBuffer };
  modes?: TerminalScreenModes;
  getSelection(): string;
}

const DEFAULT_TERMINAL_MODES: TerminalModes = {
  application_cursor_keys: false,
  application_keypad: false,
  bracketed_paste: false,
  alternate_buffer: false,
  mouse_tracking: 'none',
};

export function computeScreenFingerprintFromLines(
  lines: string[],
  cursorX: number,
  cursorY: number
): string {
  const text = lines.join('\n');
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return `${hash.toString(16)}:${cursorX}:${cursorY}`;
}

function unavailableImage(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalImageSnapshot {
  return {
    status: 'unavailable',
    bridge_reached: false,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    width: 0,
    height: 0,
    rows: 0,
    cols: 0,
    active_buffer: null,
    mime_type: 'image/png',
    data_base64: null,
    reason,
  };
}

function unavailable(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalScreenSnapshot {
  return {
    status: 'unavailable',
    bridge_reached: false,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    rows: 0,
    cols: 0,
    viewport_text: '',
    viewport_colors: [],
    cursor_x: null,
    cursor_y: null,
    cursor_line: null,
    selection: null,
    active_buffer: null,
    modes: { ...DEFAULT_TERMINAL_MODES },
    fingerprint: '',
    diff_applied: false,
    changed_rows: [],
    changed_cells: [],
    found_cells: [],
    highlighted_rows: [],
    elapsed_ms: null,
    estimated_tick_ms: null,
    changes_since_last_read: null,
    region: null,
    truncated: false,
    reason,
  };
}

function unavailableSelection(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalSelectionSnapshot {
  return {
    status: 'unavailable',
    bridge_reached: false,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    terminal_shell: request.terminal_shell ?? null,
    selection: null,
    has_selection: null,
    truncated: false,
    reason,
  };
}

export function unavailableTerminalState(
  request: TerminalStateRequestEvent,
  reason: string
): TerminalStateResponse {
  if (request.request_type === 'screen') {
    return { kind: 'screen', snapshot: unavailable(request, reason) };
  }
  if (request.request_type === 'selection') {
    return { kind: 'selection', selection: unavailableSelection(request, reason) };
  }
  if (request.request_type === 'image') {
    return { kind: 'image', image: unavailableImage(request, reason) };
  }
  const result: TerminalDraftWritebackResult = {
    terminal_id: request.terminal_id,
    bridge_reached: false,
    status: 'unavailable',
    resolution: 'missing',
    candidates: [],
    mode: request.writeback_mode ?? null,
    reason,
  };
  return { kind: 'draft_writeback', result };
}

export interface CachedScreenFrame {
  rows: number;
  cols: number;
  lines: string[];
  regionKey?: string;
  capturedAtMs?: number;
  changeSeq?: number;
  highlightedRows?: TerminalHighlightedRow[];
}

export interface TerminalScreenCadence {
  changeTimestamps: readonly number[];
  changeSeq: number;
}

export interface ScreenRegionBounds {
  rowStart: number;
  rowEnd: number;
  colStart: number;
  colEnd: number;
  isCropped: boolean;
  regionKey: string;
}

export function resolveScreenRegion(
  totalRows: number,
  totalCols: number,
  request: Pick<TerminalStateRequestEvent, 'row_start' | 'row_end' | 'col_start' | 'col_end'>
): ScreenRegionBounds {
  const maxRow = Math.max(0, totalRows - 1);
  const maxCol = Math.max(0, totalCols - 1);
  const hasRowStart = request.row_start !== null && request.row_start !== undefined;
  const hasRowEnd = request.row_end !== null && request.row_end !== undefined;
  const hasColStart = request.col_start !== null && request.col_start !== undefined;
  const hasColEnd = request.col_end !== null && request.col_end !== undefined;

  const rowStart = hasRowStart
    ? Math.max(0, Math.min(maxRow, Math.floor(request.row_start!)))
    : 0;
  const rowEnd = hasRowEnd
    ? Math.max(rowStart, Math.min(maxRow, Math.floor(request.row_end!)))
    : maxRow;
  const colStart = hasColStart
    ? Math.max(0, Math.min(maxCol, Math.floor(request.col_start!)))
    : 0;
  const colEnd = hasColEnd
    ? Math.max(colStart, Math.min(maxCol, Math.floor(request.col_end!)))
    : maxCol;
  const isCropped =
    rowStart > 0 || rowEnd < maxRow || colStart > 0 || colEnd < maxCol;
  return {
    rowStart,
    rowEnd,
    colStart,
    colEnd,
    isCropped,
    regionKey: `${rowStart}:${rowEnd}:${colStart}:${colEnd}`,
  };
}

function sliceLineColumns(text: string, colStart: number, colEnd: number, isCropped: boolean): string {
  if (!isCropped) return text;
  const chars = Array.from(text);
  if (colStart >= chars.length) return '';
  return chars.slice(colStart, colEnd + 1).join('');
}

const MAX_CHANGED_CELL_RUNS = 48;
const MAX_FOUND_CELL_MATCHES = 64;

function findPatternMatchesOnScreen(
  rawLines: readonly string[],
  rowObjects: ReadonlyArray<TerminalScreenLine | undefined>,
  rowStart: number,
  colStart: number,
  pattern: string
): TerminalChangedCell[] {
  if (!pattern) return [];
  let re: RegExp | null = null;
  try {
    re = new RegExp(pattern, 'g');
  } catch {
    re = null;
  }
  const matches: TerminalChangedCell[] = [];
  for (let i = 0; i < rawLines.length && matches.length < MAX_FOUND_CELL_MATCHES; i += 1) {
    const line = rawLines[i];
    const lineObj = rowObjects[i];
    const realRow = rowStart + i;
    if (re) {
      re.lastIndex = 0;
      let m: RegExpExecArray | null;
      while ((m = re.exec(line)) !== null && matches.length < MAX_FOUND_CELL_MATCHES) {
        const text = m[0];
        if (text.length === 0) {
          re.lastIndex += 1;
          continue;
        }
        const colOffset = Array.from(line.slice(0, m.index)).length;
        const absCol = colStart + colOffset;
        const cell = lineObj?.getCell?.(absCol);
        const fg = cell && !cell.isFgDefault() ? cell.getFgColor() : null;
        const entry: TerminalChangedCell = { row: realRow, col: absCol, text };
        if (fg !== null) entry.fg = fg;
        matches.push(entry);
      }
    } else {
      let idx = 0;
      while (idx <= line.length && matches.length < MAX_FOUND_CELL_MATCHES) {
        const found = line.indexOf(pattern, idx);
        if (found < 0) break;
        const colOffset = Array.from(line.slice(0, found)).length;
        const absCol = colStart + colOffset;
        const cell = lineObj?.getCell?.(absCol);
        const fg = cell && !cell.isFgDefault() ? cell.getFgColor() : null;
        const entry: TerminalChangedCell = { row: realRow, col: absCol, text: pattern };
        if (fg !== null) entry.fg = fg;
        matches.push(entry);
        idx = found + Math.max(1, pattern.length);
      }
    }
  }
  return matches;
}

function computeChangedCellsForRow(
  rowIndex: number,
  colStart: number,
  priorLine: string,
  curLine: string,
  lineObj: TerminalScreenLine | undefined,
  out: TerminalChangedCell[]
): boolean {
  const prevChars = Array.from(priorLine);
  const curChars = Array.from(curLine);
  const maxLen = Math.max(prevChars.length, curChars.length);
  let runStart = -1;
  let runText = '';
  let runFg: number | null = null;

  const flushRun = () => {
    if (runStart < 0) return true;
    if (out.length >= MAX_CHANGED_CELL_RUNS) {
      return false;
    }
    const entry: TerminalChangedCell = {
      row: rowIndex,
      col: colStart + runStart,
      text: runText,
    };
    if (runFg !== null) {
      entry.fg = runFg;
    }
    out.push(entry);
    runStart = -1;
    runText = '';
    runFg = null;
    return true;
  };

  for (let c = 0; c < maxLen; c += 1) {
    const prevCh = prevChars[c] ?? ' ';
    const curCh = curChars[c] ?? ' ';
    if (prevCh === curCh) {
      if (!flushRun()) return false;
      continue;
    }
    const cell = lineObj?.getCell?.(colStart + c);
    const fg = cell && !cell.isFgDefault() ? cell.getFgColor() : null;
    if (runStart >= 0 && fg === runFg) {
      runText += curCh;
    } else {
      if (!flushRun()) return false;
      runStart = c;
      runText = curCh;
      runFg = fg;
    }
  }
  return flushRun();
}

function medianPositiveDeltaMs(timestamps: readonly number[]): number | null {
  const deltas: number[] = [];
  for (let i = 1; i < timestamps.length; i += 1) {
    const dt = timestamps[i] - timestamps[i - 1];
    if (dt > 0 && dt <= 2_000) {
      deltas.push(dt);
    }
  }
  if (deltas.length === 0) return null;
  deltas.sort((a, b) => a - b);
  return Math.round(deltas[Math.floor(deltas.length / 2)]);
}

function estimateTickCadenceMs(
  previousFramesByFingerprint: Map<string, CachedScreenFrame> | undefined,
  nowMs: number,
  cadence?: TerminalScreenCadence
): number | null {
  if (cadence && cadence.changeTimestamps.length >= 2) {
    return medianPositiveDeltaMs(cadence.changeTimestamps);
  }
  if (!previousFramesByFingerprint || previousFramesByFingerprint.size === 0) {
    return null;
  }
  const timestamps: number[] = [];
  for (const frame of previousFramesByFingerprint.values()) {
    if (typeof frame.capturedAtMs === 'number') {
      timestamps.push(frame.capturedAtMs);
    }
  }
  timestamps.push(nowMs);
  return medianPositiveDeltaMs(timestamps);
}

interface RowHighlightScan {
  row: number;
  trimmed: string;
  inverseCells: number;
  dominantBg: string | null;
  dominantBgCells: number;
}

/**
 * Detect rows with visual selection/focus highlights (reverse video or a
 * distinct non-canvas background bar) across any TUI (k9s, btop, htop, fzf,
 * vim, mc, lazygit, etc.). Uniform full-screen background fills are filtered
 * out automatically so dark-themed apps do not report every row as selected.
 */
function detectHighlightedRows(scans: RowHighlightScan[]): TerminalHighlightedRow[] {
  const MAX_HIGHLIGHTED_ROWS = 12;
  const nonEmptyRows = scans.filter((s) => s.trimmed.length > 0).length;
  const bgRowCounts = new Map<string, number>();
  for (const s of scans) {
    if (s.dominantBg) {
      bgRowCounts.set(s.dominantBg, (bgRowCounts.get(s.dominantBg) ?? 0) + 1);
    }
  }
  const canvasBgs = new Set<string>();
  // Any single background color covering >= 25% of non-empty rows (at least 4
  // rows) is a canvas/checkerboard/pane background rather than a selection bar.
  const uniformThreshold = Math.max(4, Math.ceil(Math.max(nonEmptyRows, 1) * 0.25));
  for (const [bg, count] of bgRowCounts.entries()) {
    if (count >= uniformThreshold) {
      canvasBgs.add(bg);
    }
  }

  const inverseMatches: TerminalHighlightedRow[] = [];
  const bgMatches: TerminalHighlightedRow[] = [];
  for (const s of scans) {
    if (!s.trimmed) continue;
    if (s.inverseCells >= 2) {
      inverseMatches.push({ row: s.row, text: s.trimmed, style: 'inverse' });
      continue;
    }
    if (
      s.dominantBg &&
      !canvasBgs.has(s.dominantBg) &&
      (s.dominantBgCells >= 4 ||
        (s.trimmed.length >= 2 && s.dominantBgCells >= Math.ceil(s.trimmed.length * 0.5)))
    ) {
      bgMatches.push({ row: s.row, text: s.trimmed, style: 'bg' });
    }
  }

  const combined = [...inverseMatches, ...bgMatches];
  if (combined.length <= MAX_HIGHLIGHTED_ROWS) {
    return combined.sort((a, b) => a.row - b.row);
  }
  // Prefer inverse-video rows first if a colorful dashboard exceeds the cap.
  return combined.slice(0, MAX_HIGHLIGHTED_ROWS).sort((a, b) => a.row - b.row);
}

export function buildTerminalScreenSnapshot(
  request: TerminalStateRequestEvent,
  source: TerminalScreenSource | null,
  outputTruncated: boolean,
  previousFramesByFingerprint?: Map<string, CachedScreenFrame>,
  cadence?: TerminalScreenCadence
): TerminalScreenSnapshot {
  if (!source) {
    return unavailable(request, 'The live xterm instance is not available');
  }
  if (outputTruncated) {
    return unavailable(
      request,
      'The xterm instance started after output history had already been truncated'
    );
  }

  const buffer = source.buffer.active;
  const region = resolveScreenRegion(source.rows, source.cols, request);
  const rawLines: string[] = [];
  const rowObjects: Array<TerminalScreenLine | undefined> = [];
  const colorLines: string[] = [];
  const rowScans: RowHighlightScan[] = [];
  for (let row = region.rowStart; row <= region.rowEnd && row < source.rows; row += 1) {
    const line = buffer.getLine(buffer.viewportY + row);
    rowObjects.push(line);
    const fullText = line?.translateToString(false) ?? '';
    const text = sliceLineColumns(
      fullText,
      region.colStart,
      region.colEnd,
      region.colStart > 0 || region.colEnd < Math.max(0, source.cols - 1)
    );
    rawLines.push(text);
    const trimmed = text.replace(/\s+$/, '');
    if (line?.getCell) {
      const fgSet = new Set<number>();
      let inverseCells = 0;
      const bgCounts = new Map<string, number>();
      const scanEnd = Math.min(Math.max(fullText.length, source.cols) - 1, region.colEnd);
      for (let col = region.colStart; col <= scanEnd; col += 1) {
        const cell = line.getCell(col);
        if (!cell) continue;
        if (col < fullText.length && !cell.isFgDefault()) {
          fgSet.add(cell.getFgColor());
        }
        if (cell.isInverse?.()) {
          inverseCells += 1;
        }
        if (cell.isBgDefault && !cell.isBgDefault()) {
          const bgColor = cell.getBgColor?.() ?? 0;
          const bgKey = `${cell.isBgRGB?.() ? 'r' : 'p'}:${bgColor}`;
          bgCounts.set(bgKey, (bgCounts.get(bgKey) ?? 0) + 1);
        }
      }
      colorLines.push(fgSet.size > 0 ? Array.from(fgSet).join(',') : '');
      let dominantBg: string | null = null;
      let dominantBgCells = 0;
      for (const [k, count] of bgCounts.entries()) {
        if (count > dominantBgCells) {
          dominantBg = k;
          dominantBgCells = count;
        }
      }
      rowScans.push({
        row,
        trimmed,
        inverseCells,
        dominantBg,
        dominantBgCells,
      });
    } else {
      colorLines.push('');
    }
  }

  const nowMs = Date.now();
  const baseFingerprint = computeScreenFingerprintFromLines(
    rawLines,
    buffer.cursorX,
    buffer.cursorY
  );
  const fingerprint = region.isCropped
    ? `${baseFingerprint}@${region.regionKey}`
    : baseFingerprint;
  const sinceFp = request.since_fingerprint ?? null;
  const priorFrame =
    sinceFp && previousFramesByFingerprint
      ? previousFramesByFingerprint.get(sinceFp)
      : undefined;
  const elapsedMs =
    priorFrame?.capturedAtMs !== undefined
      ? Math.max(0, nowMs - priorFrame.capturedAtMs)
      : null;
  const estimatedTickMs = estimateTickCadenceMs(
    previousFramesByFingerprint,
    nowMs,
    cadence
  );
  const changesSinceLastRead =
    cadence && priorFrame?.changeSeq !== undefined
      ? Math.max(0, cadence.changeSeq - priorFrame.changeSeq)
      : null;

  const highlightedRows = detectHighlightedRows(rowScans);

  if (previousFramesByFingerprint && !request.skip_cache) {
    previousFramesByFingerprint.set(fingerprint, {
      rows: source.rows,
      cols: source.cols,
      lines: rawLines,
      regionKey: region.regionKey,
      capturedAtMs: nowMs,
      changeSeq: cadence?.changeSeq,
      highlightedRows,
    });
    while (previousFramesByFingerprint.size > 16) {
      const oldest = previousFramesByFingerprint.keys().next().value;
      if (oldest === undefined) break;
      previousFramesByFingerprint.delete(oldest);
    }
  }

  const includeRowNumbers = Boolean(request.include_row_numbers);
  const trimTrailing = Boolean(request.trim_trailing_spaces) || includeRowNumbers;
  const rowWidth = Math.max(2, String(Math.max(0, source.rows - 1)).length);
  const formatIndexedLine = (row: number, text: string) =>
    `${String(row).padStart(rowWidth, '0')}: ${text.replace(/\s+$/, '')}`;

  let diffApplied = false;
  const changedRows: TerminalChangedRow[] = [];
  let changedCells: TerminalChangedCell[] = [];
  let formattedText: string;

  const priorRegionMatches =
    !priorFrame?.regionKey || priorFrame.regionKey === region.regionKey;
  if (
    priorFrame &&
    priorRegionMatches &&
    priorFrame.rows === source.rows &&
    priorFrame.cols === source.cols &&
    priorFrame.lines.length === rawLines.length
  ) {
    diffApplied = true;
    let cellsOverflowed = false;
    for (let i = 0; i < rawLines.length; i += 1) {
      if (rawLines[i] !== priorFrame.lines[i]) {
        const realRow = region.rowStart + i;
        changedRows.push({
          row: realRow,
          text: rawLines[i].replace(/\s+$/, ''),
        });
        if (!cellsOverflowed) {
          const ok = computeChangedCellsForRow(
            realRow,
            region.colStart,
            priorFrame.lines[i],
            rawLines[i],
            rowObjects[i],
            changedCells
          );
          if (!ok) {
            cellsOverflowed = true;
            changedCells = [];
          }
        }
      }
    }
    formattedText = changedRows
      .map((entry) => formatIndexedLine(entry.row, entry.text))
      .join('\n');
  } else if (includeRowNumbers) {
    formattedText = rawLines
      .map((line, i) => formatIndexedLine(region.rowStart + i, line))
      .join('\n');
  } else if (trimTrailing) {
    formattedText = rawLines.map((line) => line.replace(/\s+$/, '')).join('\n');
  } else {
    formattedText = rawLines.join('\n');
  }

  const chars = Array.from(formattedText);
  const maxChars = Math.max(1, Math.min(request.max_chars, 40_000));
  const truncated = chars.length > maxChars;
  const selection = source.getSelection();
  const cursorOffset = buffer.cursorY - region.rowStart;
  const rawCursorLine =
    cursorOffset >= 0 && cursorOffset < rawLines.length
      ? rawLines[cursorOffset].replace(/\s+$/, '')
      : '';
  const returnedHighlightedRows =
    diffApplied && priorFrame?.highlightedRows !== undefined
      ? (() => {
          const priorByRow = new Map(
            priorFrame.highlightedRows.map((entry) => [entry.row, entry])
          );
          return highlightedRows.filter((entry) => {
            const prev = priorByRow.get(entry.row);
            return !prev || prev.text !== entry.text || prev.style !== entry.style;
          });
        })()
      : highlightedRows;
  const foundCells = request.find_pattern
    ? findPatternMatchesOnScreen(
        rawLines,
        rowObjects,
        region.rowStart,
        region.colStart,
        request.find_pattern
      )
    : [];

  return {
    status: 'available',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    rows: source.rows,
    cols: source.cols,
    viewport_text: chars.slice(0, maxChars).join(''),
    viewport_colors: diffApplied ? [] : colorLines,
    cursor_x: buffer.cursorX,
    cursor_y: buffer.cursorY,
    cursor_line: rawCursorLine.length > 0 ? rawCursorLine : null,
    selection: selection || null,
    active_buffer: buffer.type,
    modes: {
      application_cursor_keys: Boolean(source.modes?.applicationCursorKeysMode),
      application_keypad: Boolean(source.modes?.applicationKeypadMode),
      bracketed_paste: Boolean(source.modes?.bracketedPasteMode),
      alternate_buffer: buffer.type === 'alternate',
      mouse_tracking: source.modes?.mouseTrackingMode ?? 'none',
    },
    fingerprint,
    diff_applied: diffApplied,
    changed_rows: changedRows,
    changed_cells: changedCells,
    found_cells: foundCells,
    highlighted_rows: returnedHighlightedRows,
    elapsed_ms: elapsedMs,
    estimated_tick_ms: estimatedTickMs,
    changes_since_last_read: changesSinceLastRead,
    region: region.isCropped
      ? {
          row_start: region.rowStart,
          row_end: region.rowEnd,
          col_start: region.colStart,
          col_end: region.colEnd,
        }
      : null,
    truncated,
    reason: null,
  };
}

export function buildTerminalSelectionSnapshot(
  request: TerminalStateRequestEvent,
  source: TerminalScreenSource | null,
  outputTruncated: boolean
): TerminalSelectionSnapshot {
  if (!source) {
    return unavailableSelection(request, 'The live xterm instance is not available');
  }
  if (outputTruncated) {
    return unavailableSelection(
      request,
      'The xterm instance started after output history had already been truncated'
    );
  }

  const chars = Array.from(source.getSelection());
  const maxChars = Math.max(1, Math.min(request.max_chars, 16_000));
  const truncated = chars.length > maxChars;
  const selection = chars.slice(0, maxChars).join('');

  return {
    status: 'available',
    bridge_reached: true,
    terminal_id: request.terminal_id,
    resolution: 'missing',
    candidates: [],
    captured_at: new Date().toISOString(),
    terminal_shell: request.terminal_shell ?? null,
    selection,
    has_selection: selection.length > 0,
    truncated,
    reason: null,
  };
}
