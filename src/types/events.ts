import type { AgentTask, Conversation, Question } from './agent';
import type { ChatCompletionChunk } from './llm';
import type {
  TerminalAgentInputEvent,
  TerminalCoopModeEvent,
  TerminalFastSyncEvent,
  TerminalHighlightEvent,
  TerminalStateRequestEvent,
  TerminalStatus,
  TerminalWatchStateEvent,
} from './terminal';

export interface AgentStreamDeltaEvent {
  conversation_id: string;
  message_id: string;
  content_delta: string;
  reasoning_delta: string;
}

export interface AgentAskQuestionEvent {
  question_id: string;
  conversation_id: string;
  questions: Question[];
}

export interface AgentCommandApprovalEvent {
  approval_id: string;
  conversation_id: string;
  command: string;
  summary: string;
  source_label?: string;
  allowlist_suggestion?: string;
}

export interface AgentCommandApprovalResolvedEvent {
  approval_id: string;
  conversation_id: string;
  reason: 'approved' | 'denied' | 'timeout' | 'cancelled' | 'expired' | string;
}

export interface TerminalOutputEvent {
  terminal_id: string;
  data: string;
}

export interface TerminalStatusEvent {
  terminal_id: string;
  status: TerminalStatus;
}

export interface FsChangeEvent {
  path: string;
  kind: string;
}

export type GlobalShortcutPayload = 'command-palette' | 'toggle-terminal';

export interface TauriEventMap {
  'agent-stream-delta': AgentStreamDeltaEvent;
  'agent-conversation-update': Conversation;
  'agent-task-update': AgentTask;
  'agent-ask-question': AgentAskQuestionEvent;
  'agent-command-approval': AgentCommandApprovalEvent;
  'agent-command-approval-resolved': AgentCommandApprovalResolvedEvent;
  'terminal-output': TerminalOutputEvent;
  'terminal-status': TerminalStatusEvent;
  'terminal-state-request': TerminalStateRequestEvent;
  'terminal-coop-mode': TerminalCoopModeEvent;
  'terminal-agent-input': TerminalAgentInputEvent;
  'terminal-highlight': TerminalHighlightEvent;
  'terminal-watch-state': TerminalWatchStateEvent;
  'terminal-fast-sync': TerminalFastSyncEvent;
  'fs-change': FsChangeEvent;
  'global-shortcut': GlobalShortcutPayload;
  'llm-stream-chunk': ChatCompletionChunk;
}

export type TauriEventName = keyof TauriEventMap;
