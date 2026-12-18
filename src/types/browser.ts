export interface LogicalBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface BrowserConsoleEntry {
  level: 'log' | 'info' | 'warn' | 'error' | 'debug' | string;
  message: string;
  source?: string | null;
  line?: number | null;
  timestamp: string;
}

export interface BrowserSession {
  id: string;
  conversation_id?: string | null;
  url: string;
  title: string;
  is_loading: boolean;
  can_go_back: boolean;
  can_go_forward: boolean;
  visible: boolean;
  bounds: LogicalBounds;
  created_at: string;
}

export interface BrowserAgentActivity {
  session_id: string;
  conversation_id?: string | null;
  action: string;
  detail: string;
}

export interface AgentOpenBrowserEvent {
  conversation_id: string;
  session: BrowserSession;
}
