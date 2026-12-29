import { safeInvoke } from '../utils/tauri';
import type {
  MCPServer,
  MCPServerConfig,
  MCPTool,
  MCPToolCallRequest,
  MCPToolCallResponse,
} from '../types';

export function listServers(): Promise<MCPServer[]> {
  return safeInvoke<MCPServer[]>('list_servers');
}

export function reloadServers(): Promise<MCPServer[]> {
  return safeInvoke<MCPServer[]>('reload_servers');
}

export function addServer(config: MCPServerConfig): Promise<MCPServer> {
  return safeInvoke<MCPServer>('add_server', { config });
}

export function removeServer(id: string): Promise<void> {
  return safeInvoke<void>('remove_server', { id });
}

export function connectServer(id: string): Promise<MCPServer> {
  return safeInvoke<MCPServer>('connect_server', { id });
}

export function disconnectServer(id: string): Promise<MCPServer> {
  return safeInvoke<MCPServer>('disconnect_server', { id });
}

export function listTools(serverId?: string | null): Promise<MCPTool[]> {
  return safeInvoke<MCPTool[]>('list_tools', {
    server_id: serverId ?? null,
  });
}

export interface McpHostStatus {
  running: boolean;
  url: string | null;
  port: number | null;
  discovery_file: string;
  expose_browser_tools: boolean;
  shared_terminal_count: number;
  token_preview: string | null;
}

export function callTool(request: MCPToolCallRequest): Promise<MCPToolCallResponse> {
  return safeInvoke<MCPToolCallResponse>('call_tool', { request });
}

export function getMcpHostStatus(): Promise<McpHostStatus> {
  return safeInvoke<McpHostStatus>('get_mcp_host_status');
}

export function setMcpHostEnabled(params: {
  enabled: boolean;
  exposeBrowserTools?: boolean;
  port?: number | null;
}): Promise<McpHostStatus> {
  return safeInvoke<McpHostStatus>('set_mcp_host_enabled', {
    enabled: params.enabled,
    expose_browser_tools: params.exposeBrowserTools ?? null,
    port: params.port ?? null,
  });
}
