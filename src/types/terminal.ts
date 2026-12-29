export type TerminalStatus =
  | 'starting'
  | 'running'
  | { exited: number }
  | 'closed';

export type TerminalCoopMode = 'watch' | 'co_pilot' | 'drive';

export interface Terminal {
  id: string;
  conversation_id?: string | null;
  pid?: number | null;
  shell: string;
  args: string[];
  cwd?: string | null;
  cols: number;
  rows: number;
  status: TerminalStatus;
  coop_mode?: TerminalCoopMode;
  mcp_shared?: boolean;
  created_at: string;
  last_activity: string;
}

export interface SpawnTerminalRequest {
  shell?: string | null;
  args?: string[] | null;
  cwd?: string | null;
  cols?: number | null;
  rows?: number | null;
}

export interface WriteTerminalRequest {
  terminal_id: string;
  data: string;
}

export interface ResizeTerminalRequest {
  terminal_id: string;
  cols: number;
  rows: number;
}

export interface TerminalResizeResult {
  terminal_id: string;
  requested_cols: number;
  requested_rows: number;
  actual_cols: number | null;
  actual_rows: number | null;
}

export type TerminalTargetResolution =
  | 'explicit'
  | 'focused'
  | 'single_candidate'
  | 'ambiguous'
  | 'missing';

export type TerminalDraftWritebackMode = 'replace_draft' | 'append';

export interface TerminalDraftWritebackResult {
  terminal_id: string;
  bridge_reached: boolean;
  status:
    | 'applied'
    | 'not_inserted'
    | 'ambiguous'
    | 'stale_selection'
    | 'no_selection'
    | 'unavailable';
  resolution: TerminalTargetResolution;
  candidates: string[];
  mode: TerminalDraftWritebackMode | null;
  reason: string | null;
}

export interface TerminalOutput {
  terminal_id: string;
  data: string;
  exit_code?: number | null;
}

export interface TerminalScreenChangeEvent {
  terminal_id: string;
  conversation_id: string;
  fingerprint: string;
  changed_at_ms: number;
}

export interface TerminalStateRequestEvent {
  request_id: string;
  conversation_id: string;
  terminal_id: string;
  terminal_shell?: string | null;
  request_type: 'screen' | 'selection' | 'draft_writeback' | 'image';
  max_chars: number;
  selected_text?: string | null;
  replacement_text?: string | null;
  writeback_mode?: TerminalDraftWritebackMode | null;
  since_fingerprint?: string | null;
  include_row_numbers?: boolean;
  trim_trailing_spaces?: boolean;
  include_ruler?: boolean;
  row_start?: number | null;
  row_end?: number | null;
  col_start?: number | null;
  col_end?: number | null;
  skip_cache?: boolean;
  find_pattern?: string | null;
}

export interface TerminalSelectionSnapshot {
  status: 'available' | 'unavailable';
  bridge_reached: boolean;
  terminal_id: string;
  resolution: TerminalTargetResolution;
  candidates: string[];
  captured_at: string;
  terminal_shell: string | null;
  selection: string | null;
  has_selection: boolean | null;
  truncated: boolean;
  reason: string | null;
}

export interface TerminalModes {
  application_cursor_keys: boolean;
  application_keypad: boolean;
  bracketed_paste: boolean;
  alternate_buffer: boolean;
  mouse_tracking: 'none' | 'x10' | 'vt200' | 'drag' | 'any';
}

export type TerminalShellPhase =
  | 'unknown'
  | 'prompt'
  | 'input'
  | 'running'
  | 'command_finished';

export interface TerminalShellState {
  phase: TerminalShellPhase;
  last_exit_code: number | null;
  command_count: number;
}

export interface TerminalChangedRow {
  row: number;
  text: string;
}

export interface TerminalChangedCell {
  row: number;
  col: number;
  text: string;
  fg?: number | null;
}

export interface TerminalScreenRegion {
  row_start: number;
  row_end: number;
  col_start: number;
  col_end: number;
}

export interface TerminalFastSyncEvent {
  terminal_id: string;
  fast: boolean;
}

export interface TerminalHighlightedRow {
  row: number;
  text: string;
  style: 'inverse' | 'bg';
}

export interface TerminalScreenSnapshot {
  status: 'available' | 'unavailable';
  bridge_reached: boolean;
  terminal_id: string;
  resolution: TerminalTargetResolution;
  candidates: string[];
  captured_at: string;
  rows: number;
  cols: number;
  viewport_text: string;
  viewport_colors: string[];
  cursor_x: number | null;
  cursor_y: number | null;
  cursor_line?: string | null;
  selection: string | null;
  active_buffer: string | null;
  modes?: TerminalModes;
  fingerprint?: string;
  diff_applied?: boolean;
  changed_rows?: TerminalChangedRow[];
  changed_cells?: TerminalChangedCell[];
  found_cells?: TerminalChangedCell[];
  highlighted_rows?: TerminalHighlightedRow[];
  elapsed_ms?: number | null;
  estimated_tick_ms?: number | null;
  changes_since_last_read?: number | null;
  region?: TerminalScreenRegion | null;
  human_idle_ms?: number | null;
  shell_state?: TerminalShellState;
  truncated: boolean;
  reason: string | null;
}

export interface TerminalImageSnapshot {
  status: 'available' | 'unavailable';
  bridge_reached: boolean;
  terminal_id: string;
  resolution: TerminalTargetResolution;
  candidates: string[];
  captured_at: string;
  width: number;
  height: number;
  rows: number;
  cols: number;
  active_buffer: string | null;
  mime_type: string;
  data_base64: string | null;
  reason: string | null;
}

export interface TerminalCoopModeEvent {
  terminal_id: string;
  coop_mode: TerminalCoopMode;
}

export interface TerminalMcpSharedEvent {
  terminal_id: string;
  mcp_shared: boolean;
}

export interface TerminalAgentInputEvent {
  terminal_id: string;
  summary: string;
  bytes_written: number;
  timestamp_ms: number;
}

export interface TerminalHighlightPoint {
  row: number;
  col: number;
}

export type TerminalHighlightColor = 'amber' | 'orange' | 'cyan' | 'green' | 'red';

export interface TerminalHighlightEvent {
  terminal_id: string;
  row_start: number;
  row_end: number;
  col_start?: number | null;
  col_end?: number | null;
  path?: TerminalHighlightPoint[] | null;
  color?: TerminalHighlightColor | string | null;
  label?: string | null;
  duration_ms: number;
}

export interface TerminalWatchStateEvent {
  terminal_id: string;
  watching: boolean;
}

export type TerminalStateResponse =
  | { kind: 'screen'; snapshot: TerminalScreenSnapshot }
  | { kind: 'selection'; selection: TerminalSelectionSnapshot }
  | { kind: 'draft_writeback'; result: TerminalDraftWritebackResult }
  | { kind: 'image'; image: TerminalImageSnapshot };

export interface ParsedTerminalStatus {
  kind: 'starting' | 'running' | 'exited' | 'closed';
  label: string;
  exitCode: number | null;
}

export function isTerminalAlive(status: TerminalStatus | undefined | null): boolean {
  return status === 'starting' || status === 'running';
}

export function getTerminalExitCode(status: TerminalStatus | undefined | null): number | null {
  if (status && typeof status === 'object' && 'exited' in status) {
    return status.exited;
  }
  return null;
}

export function formatTerminalStatus(status: TerminalStatus | undefined | null): ParsedTerminalStatus {
  if (status === 'starting') {
    return { kind: 'starting', label: 'starting', exitCode: null };
  }
  if (status === 'running') {
    return { kind: 'running', label: 'running', exitCode: null };
  }
  if (status && typeof status === 'object' && 'exited' in status) {
    return {
      kind: 'exited',
      label: `exited (${status.exited})`,
      exitCode: status.exited,
    };
  }
  return { kind: 'closed', label: 'closed', exitCode: null };
}
