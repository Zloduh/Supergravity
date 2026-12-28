import { safeInvoke, safeListen, type UnlistenFn } from '../utils/tauri';
import type {
  AgentAskQuestionEvent,
  AgentCommandApprovalEvent,
  AgentCommandApprovalResolvedEvent,
  AgentStreamDeltaEvent,
  AgentTask,
  ArtifactInfo,
  Conversation,
  PendingPlanReview,
  StartAgentTaskRequest,
  WorktreeMode,
} from '../types';

export function startAgentTask(request: StartAgentTaskRequest): Promise<AgentTask> {
  return safeInvoke<AgentTask>('start_agent_task', { request });
}

export function steerAgentTask(
  conversationId: string,
  prompt: string,
  images: string[] = []
): Promise<boolean> {
  return safeInvoke<boolean>('steer_agent_task', {
    conversation_id: conversationId,
    prompt,
    images,
  });
}

export function cancelAgentTask(taskId: string): Promise<AgentTask> {
  return safeInvoke<AgentTask>('cancel_agent_task', { task_id: taskId });
}

export function runScheduledTask(taskId: string): Promise<string> {
  return safeInvoke<string>('run_scheduled_task', { task_id: taskId });
}

export function cancelConversationTasks(conversationId: string): Promise<AgentTask[]> {
  return safeInvoke<AgentTask[]>('cancel_conversation_tasks', {
    conversation_id: conversationId,
  });
}

export function getAgentStatus(taskId: string): Promise<AgentTask | null> {
  return safeInvoke<AgentTask | null>('get_agent_status', { task_id: taskId });
}

export function listConversations(): Promise<Conversation[]> {
  return safeInvoke<Conversation[]>('list_conversations');
}

export function createConversation(params?: {
  conversation_id?: string | null;
  title?: string | null;
  system_prompt?: string | null;
  workspace_path?: string | null;
  project_id?: string | null;
  worktree_mode?: WorktreeMode | null;
}): Promise<Conversation> {
  const payload: Record<string, unknown> = {
    title: params?.title ?? null,
    system_prompt: params?.system_prompt ?? null,
    workspace_path: params?.workspace_path ?? null,
  };
  if (params?.conversation_id !== undefined && params.conversation_id !== null) {
    payload.conversation_id = params.conversation_id;
  }
  if (params?.project_id !== undefined && params.project_id !== null) {
    payload.project_id = params.project_id;
  }
  if (params?.worktree_mode !== undefined && params.worktree_mode !== null) {
    payload.worktree_mode = params.worktree_mode;
  }
  return safeInvoke<Conversation>('create_conversation', payload);
}

export function moveConversationToProject(params: {
  conversation_id: string;
  project_id?: string | null;
  workspace_path?: string | null;
  worktree_mode?: WorktreeMode | null;
}): Promise<Conversation> {
  return safeInvoke<Conversation>('create_conversation', {
    conversation_id: params.conversation_id,
    title: null,
    system_prompt: null,
    workspace_path: params.workspace_path ?? null,
    project_id: params.project_id ?? '',
    worktree_mode: params.worktree_mode ?? null,
  });
}

export function renameConversation(
  conversationId: string,
  title: string
): Promise<Conversation> {
  return safeInvoke<Conversation>('rename_conversation', {
    conversation_id: conversationId,
    title,
  });
}

export function setConversationReasoningEffort(
  conversationId: string,
  reasoningEffort: 'low' | 'medium' | 'high' | null
): Promise<Conversation> {
  return safeInvoke<Conversation>('set_conversation_reasoning_effort', {
    conversation_id: conversationId,
    reasoning_effort: reasoningEffort,
  });
}

export function deleteConversation(conversationId: string): Promise<void> {
  return safeInvoke<void>('delete_conversation', { conversation_id: conversationId });
}

export function getConversation(conversationId: string): Promise<Conversation | null> {
  return safeInvoke<Conversation | null>('get_conversation', {
    conversation_id: conversationId,
  });
}

export function answerQuestion(
  questionId: string,
  answers: Record<string, string[]> | unknown
): Promise<void> {
  return safeInvoke<void>('answer_question', {
    question_id: questionId,
    answers,
  });
}

export function approveCommand(
  approvalId: string,
  approved: boolean,
  alwaysAllowPattern?: string
): Promise<void> {
  const payload: Record<string, unknown> = {
    approval_id: approvalId,
    approved,
  };
  if (alwaysAllowPattern !== undefined && alwaysAllowPattern.trim().length > 0) {
    payload.always_allow_pattern = alwaysAllowPattern.trim();
  }
  return safeInvoke<void>('approve_command', payload);
}

export function listArtifacts(
  conversationId: string,
  includeTrash = false
): Promise<ArtifactInfo[]> {
  return safeInvoke<ArtifactInfo[]>('list_artifacts', {
    conversation_id: conversationId,
    include_trash: includeTrash,
  });
}

export function moveArtifactToTrash(
  conversationId: string,
  artifactPath: string
): Promise<string> {
  return safeInvoke<string>('move_artifact_to_trash', {
    conversation_id: conversationId,
    artifact_path: artifactPath,
  });
}

export function restoreArtifact(
  conversationId: string,
  trashPath: string
): Promise<string> {
  return safeInvoke<string>('restore_artifact', {
    conversation_id: conversationId,
    trash_path: trashPath,
  });
}

export function moveArtifactToWorkspace(params: {
  conversationId: string;
  artifactPath: string;
  workspaceRoot: string;
  relativeDest: string;
  keepCopy?: boolean;
  overwrite?: boolean;
}): Promise<string> {
  return safeInvoke<string>('move_artifact_to_workspace', {
    conversation_id: params.conversationId,
    artifact_path: params.artifactPath,
    workspace_root: params.workspaceRoot,
    relative_dest: params.relativeDest,
    keep_copy: params.keepCopy ?? false,
    overwrite: params.overwrite ?? false,
  });
}

export function emptyTrash(conversationId: string): Promise<number> {
  return safeInvoke<number>('empty_trash', {
    conversation_id: conversationId,
  });
}

export function saveUpload(
  conversationId: string,
  filename: string,
  base64Data: string
): Promise<ArtifactInfo> {
  return safeInvoke<ArtifactInfo>('save_upload', {
    conversation_id: conversationId,
    filename,
    base64_data: base64Data,
  });
}

export function onAgentStreamDelta(
  handler: (payload: AgentStreamDeltaEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentStreamDeltaEvent>('agent-stream-delta', handler);
}

export function onAgentConversationUpdate(
  handler: (payload: Conversation) => void
): Promise<UnlistenFn> {
  return safeListen<Conversation>('agent-conversation-update', handler);
}

export function onAgentTaskUpdate(handler: (payload: AgentTask) => void): Promise<UnlistenFn> {
  return safeListen<AgentTask>('agent-task-update', handler);
}

export function onAgentAskQuestion(
  handler: (payload: AgentAskQuestionEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentAskQuestionEvent>('agent-ask-question', handler);
}

export function onAgentCommandApproval(
  handler: (payload: AgentCommandApprovalEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentCommandApprovalEvent>('agent-command-approval', handler);
}

export function onAgentCommandApprovalResolved(
  handler: (payload: AgentCommandApprovalResolvedEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentCommandApprovalResolvedEvent>(
    'agent-command-approval-resolved',
    handler
  );
}

export function onAgentPlanReview(
  handler: (payload: PendingPlanReview) => void
): Promise<UnlistenFn> {
  return safeListen<PendingPlanReview>('agent-plan-review', handler);
}

export interface AgentTelemetryEvent {
  conversation_id: string;
  model_state: 'ready' | 'thinking' | 'generating' | 'tooling' | string;
  tokens_generated: number;
  tokens_per_sec: number;
  context_tokens: number;
  context_limit: number;
}

export function onAgentTelemetry(
  handler: (payload: AgentTelemetryEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentTelemetryEvent>('agent-telemetry', handler);
}

export interface AgentBgTaskEvent {
  conversation_id: string;
  task_id: string;
  command: string;
  cwd: string;
  status: string;
  exit_code?: number | null;
  output_preview?: string;
}

export function onAgentBgTask(
  handler: (payload: AgentBgTaskEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentBgTaskEvent>('agent-bg-task', handler);
}

export interface AgentOpenTerminalEvent {
  conversation_id: string;
  terminal: import('../types/terminal').Terminal;
}

export function onAgentOpenTerminal(
  handler: (payload: AgentOpenTerminalEvent) => void
): Promise<UnlistenFn> {
  return safeListen<AgentOpenTerminalEvent>('agent-open-terminal', handler);
}

export function onAgentOpenBrowser(
  handler: (payload: import('../types/browser').AgentOpenBrowserEvent) => void
): Promise<UnlistenFn> {
  return safeListen<import('../types/browser').AgentOpenBrowserEvent>(
    'agent-open-browser',
    handler
  );
}
