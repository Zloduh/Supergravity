import type {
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
    highlighted_rows: [],
    elapsed_ms: null,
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
  capturedAtMs?: number;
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
  const uniformThreshold = Math.max(4, Math.ceil(Math.max(nonEmptyRows, 1) * 0.5));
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
  previousFramesByFingerprint?: Map<string, CachedScreenFrame>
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
  const rawLines: string[] = [];
  const colorLines: string[] = [];
  const rowScans: RowHighlightScan[] = [];
  for (let row = 0; row < source.rows; row += 1) {
    const line = buffer.getLine(buffer.viewportY + row);
    const text = line?.translateToString(false) ?? '';
    rawLines.push(text);
    const trimmed = text.replace(/\s+$/, '');
    if (line?.getCell) {
      const fgSet = new Set<number>();
      let inverseCells = 0;
      const bgCounts = new Map<string, number>();
      const scanCols = Math.max(text.length, source.cols);
      for (let col = 0; col < scanCols; col += 1) {
        const cell = line.getCell(col);
        if (!cell) continue;
        if (col < text.length && !cell.isFgDefault()) {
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
  const fingerprint = computeScreenFingerprintFromLines(
    rawLines,
    buffer.cursorX,
    buffer.cursorY
  );
  const sinceFp = request.since_fingerprint ?? null;
  const priorFrame =
    sinceFp && previousFramesByFingerprint
      ? previousFramesByFingerprint.get(sinceFp)
      : undefined;
  const elapsedMs =
    priorFrame?.capturedAtMs !== undefined
      ? Math.max(0, nowMs - priorFrame.capturedAtMs)
      : null;

  if (previousFramesByFingerprint) {
    previousFramesByFingerprint.set(fingerprint, {
      rows: source.rows,
      cols: source.cols,
      lines: rawLines,
      capturedAtMs: nowMs,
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
  let formattedText: string;

  if (
    priorFrame &&
    priorFrame.rows === source.rows &&
    priorFrame.cols === source.cols &&
    priorFrame.lines.length === rawLines.length
  ) {
    diffApplied = true;
    for (let row = 0; row < rawLines.length; row += 1) {
      if (rawLines[row] !== priorFrame.lines[row]) {
        changedRows.push({
          row,
          text: rawLines[row].replace(/\s+$/, ''),
        });
      }
    }
    formattedText = changedRows
      .map((entry) => formatIndexedLine(entry.row, entry.text))
      .join('\n');
  } else if (includeRowNumbers) {
    formattedText = rawLines
      .map((line, row) => formatIndexedLine(row, line))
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
  const rawCursorLine =
    buffer.cursorY >= 0 && buffer.cursorY < rawLines.length
      ? rawLines[buffer.cursorY].replace(/\s+$/, '')
      : '';
  const highlightedRows = detectHighlightedRows(rowScans);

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
    highlighted_rows: highlightedRows,
    elapsed_ms: elapsedMs,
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
