import { http } from "./http";
import type {
  AgentChatPayload,
  AgentChatResponse,
  AgentStatusResponse,
  AgentStreamEvent,
  ApiErrorBody,
  AttributeKeysResponse,
  AttributeRangeQuery,
  AttributeValueQuery,
  AttributeValuesResponse,
  Credentials,
  DeletePayload,
  DeleteResponse,
  LoginResponse,
  LogQuery,
  LogServicesResponse,
  LogsResponse,
  ProviderInput,
  ProviderTestPayload,
  ProviderTestResponse,
  ProvidersResponse,
  RecordQuery,
  RecordsResponse,
  ServicesResponse,
  SessionResponse,
  SuggestField,
  SuggestResponse,
  SuggestScope,
} from "./types";

/** 数组序列化为重复 query（attr=a&attr=b），跳过空值 */
function serializeQuery(params: Record<string, unknown>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === "") continue;
    if (Array.isArray(value)) {
      for (const item of value) search.append(key, String(item));
    } else {
      search.append(key, String(value));
    }
  }
  return search.toString();
}

/** axios 参数序列化配置：保留 `attr` 这类重复键 */
const paramsSerializer = {
  paramsSerializer: (params: Record<string, unknown>) => serializeQuery(params),
};

export async function login(payload: Credentials): Promise<LoginResponse> {
  const { data } = await http.post<LoginResponse>("/login", payload);
  return data;
}

export async function logout(): Promise<void> {
  await http.post("/logout");
}

export async function session(): Promise<SessionResponse> {
  const { data } = await http.get<SessionResponse>("/session");
  return data;
}

export async function fetchServices(): Promise<string[]> {
  const { data } = await http.get<ServicesResponse>("/services");
  return data.services;
}

export async function fetchRecords(params: RecordQuery): Promise<RecordsResponse> {
  const { data } = await http.get<RecordsResponse>("/records", { params, ...paramsSerializer });
  return data;
}

export async function fetchAttributeKeys(params: AttributeRangeQuery): Promise<string[]> {
  const { data } = await http.get<AttributeKeysResponse>("/attribute-keys", {
    params,
    ...paramsSerializer,
  });
  return data.keys;
}

export async function fetchAttributeValues(params: AttributeValueQuery): Promise<string[]> {
  const { data } = await http.get<AttributeValuesResponse>("/attribute-values", {
    params,
    ...paramsSerializer,
  });
  return data.values;
}

export async function suggest(
  field: SuggestField,
  q: string,
  scope: SuggestScope,
): Promise<string[]> {
  const { data } = await http.get<SuggestResponse>("/suggest", {
    params: { ...scope, field, q },
    ...paramsSerializer,
  });
  return data.values;
}

/** 删除数据，返回删除条数 */
export async function deleteData(payload: DeletePayload): Promise<number> {
  const { data } = await http.post<DeleteResponse>("/delete", payload);
  return data.deleted;
}

// ===== 日志 =====

/** 日志中出现过的全部服务名 */
export async function fetchLogServices(): Promise<string[]> {
  const { data } = await http.get<LogServicesResponse>("/log-services");
  return data.services;
}

/** 按服务、时间、级别、关键词、Trace ID 查询日志 */
export async function fetchLogs(params: LogQuery): Promise<LogsResponse> {
  const { data } = await http.get<LogsResponse>("/logs", { params, ...paramsSerializer });
  return data;
}

// ===== 模型服务商与模型配置 =====

/** 全部 provider（含模型）与默认项 */
export async function fetchProviders(): Promise<ProvidersResponse> {
  const { data } = await http.get<ProvidersResponse>("/providers");
  return data;
}

/** 新增 provider，返回新 id */
export async function createProvider(payload: ProviderInput): Promise<number> {
  const { data } = await http.post<{ id: number }>("/providers", payload);
  return data.id;
}

/** 更新 provider（模型列表全量同步） */
export async function updateProvider(id: number, payload: ProviderInput): Promise<void> {
  await http.put(`/providers/${id}`, payload);
}

export async function deleteProvider(id: number): Promise<void> {
  await http.delete(`/providers/${id}`);
}

/** 设置默认 provider 与默认模型 */
export async function setDefaults(providerId: number, modelId?: number): Promise<void> {
  await http.post("/settings/defaults", { providerId, modelId });
}

// ===== 分析智能体 =====

export async function fetchAgentStatus(): Promise<AgentStatusResponse> {
  const { data } = await http.get<AgentStatusResponse>("/agent/status");
  return data;
}

/** 连通性测试（真实发起一次最小问答） */
export async function testProvider(payload: ProviderTestPayload): Promise<ProviderTestResponse> {
  const { data } = await http.post<ProviderTestResponse>("/agent/test", payload, {
    timeout: 180_000,
  });
  return data;
}

/** 一次提问；智能体可能连续调用多个工具，耗时较长时不设客户端超时 */
export async function agentChat(payload: AgentChatPayload): Promise<AgentChatResponse> {
  const { data } = await http.post<AgentChatResponse>("/agent/chat", payload, { timeout: 0 });
  return data;
}

/** 清空某个会话的历史 */
export async function agentReset(conversationId: string): Promise<boolean> {
  const { data } = await http.post<{ cleared: boolean }>("/agent/reset", { conversationId });
  return data.cleared;
}

/** 流式提问的事件回调与中断信号 */
export interface AgentStreamHandlers {
  onEvent: (event: AgentStreamEvent) => void;
  signal?: AbortSignal;
}

/**
 * 流式提问：SSE 增量返回正文、推理与工具进度。
 *
 * axios 读不到流式响应体，这里用 fetch 手工解析 SSE 帧（`data:` 行）；
 * 事件类型见 [`AgentStreamEvent`]，正常以 `done`、失败以 `error` 结束。
 */
export async function agentChatStream(
  payload: AgentChatPayload,
  handlers: AgentStreamHandlers,
): Promise<void> {
  const response = await fetch("/api/agent/chat/stream", {
    method: "POST",
    credentials: "include",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
    signal: handlers.signal,
  });
  if (response.status === 401) {
    // 与 http.ts 拦截器保持一致：登录态失效时跳回登录页
    if (window.location.pathname !== "/login") window.location.assign("/login");
    throw new Error("登录态已失效，请重新登录");
  }
  if (!response.ok) {
    let detail = `请求失败（HTTP ${response.status}）`;
    try {
      const body = (await response.json()) as ApiErrorBody;
      if (body?.message) detail = body.message;
    } catch {
      // 非 JSON 响应体，沿用状态码提示
    }
    throw new Error(detail);
  }
  if (!response.body) throw new Error("当前浏览器不支持流式响应");

  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true }).replaceAll("\r", "");
    let end = buffer.indexOf("\n\n");
    while (end >= 0) {
      const data = buffer
        .slice(0, end)
        .split("\n")
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).trim())
        .join("");
      buffer = buffer.slice(end + 2);
      end = buffer.indexOf("\n\n");
      if (!data) continue;
      try {
        handlers.onEvent(JSON.parse(data) as AgentStreamEvent);
      } catch {
        // 坏帧忽略，不影响后续事件
      }
    }
  }
}
