/**
 * 后端 API 契约（v1）对应的类型，以及前端使用的数据模型类型。
 */

/** GET /api/records 返回的单条记录（扁平结构，children 由前端组装） */
export interface RecordDto {
  id: number;
  traceId: string;
  spanId: string;
  parentId: string;
  timestamp: number;
  type: "span" | "event";
  target: string;
  operation: string;
  duration: number | null;
  statusCode: string;
  attributes: Record<string, string>;
}

/** 前端组件使用的记录模型（与契约第 5 节一致） */
export interface TelemetryRecord {
  id: string;
  traceId: string;
  /** span 自身 id，用于与 parentId 匹配成树 */
  spanId?: string;
  parentId?: string;
  timestamp: number;
  type: "span" | "event";
  target: string;
  operation: string;
  duration?: number;
  statusCode?: string;
  attributes: Record<string, string>;
  children?: TelemetryRecord[];
}

/** 属性数值范围筛选（`_ns` 结尾的属性使用闭区间） */
export interface AttributeRange {
  min?: number;
  max?: number;
}

/**
 * 客户端筛选条件：target/operation 模糊，type 精确，attributes 同键 OR、不同键 AND；
 * attributeRanges 为数值闭区间，attributeSearch 为取值模糊匹配。
 */
export interface RecordFilters {
  target: string | undefined;
  operation: string | undefined;
  type: "all" | "event" | "span";
  attributes: Record<string, string[]>;
  attributeRanges: Record<string, AttributeRange>;
  attributeSearch: Record<string, string>;
}

export interface Credentials {
  username: string;
  password: string;
}

export interface LoginResponse {
  username: string;
}

export interface SessionResponse {
  username: string;
}

export interface ServicesResponse {
  services: string[];
}

export interface RecordsResponse {
  records: RecordDto[];
  truncated: boolean;
}

export interface AttributeKeysResponse {
  keys: string[];
}

export interface AttributeValuesResponse {
  values: string[];
}

export interface SuggestResponse {
  values: string[];
}

export interface DeleteResponse {
  deleted: number;
}

/** 统一错误响应体 */
export interface ApiErrorBody {
  message: string;
}

/** GET /api/records 查询参数 */
export interface RecordQuery {
  service: string;
  start?: number;
  end?: number;
  target?: string;
  operation?: string;
  type?: "span" | "event";
  /** `key:value`，可重复：同 key 多值 OR，不同 key AND */
  attr?: string[];
  order?: "asc" | "desc";
  limit?: number;
}

/** 依赖 service 与时间范围的查询（属性键、属性值） */
export interface AttributeRangeQuery {
  service: string;
  start?: number;
  end?: number;
}

export interface AttributeValueQuery extends AttributeRangeQuery {
  key: string;
}

export type SuggestField = "target" | "operation";

export interface SuggestScope {
  service: string;
  start?: number;
  end?: number;
  limit?: number;
}

export type DeleteMode = "range" | "before";

/** POST /api/delete 请求体 */
export interface DeletePayload {
  service: string | null;
  mode: DeleteMode;
  start?: number;
  end?: number;
  before?: number;
}

// ===== 模型服务商（provider）与模型配置 =====

export type ProviderKind = "openai" | "anthropic";

/** 单个模型配置 */
export interface ProviderModel {
  id: number;
  name: string;
  displayName: string;
  contextLength: number;
  maxOutputTokens: number;
  supportsImages: boolean;
  isDefault: boolean;
}

/** 一个服务商及其模型（密钥不下发，仅给出提示） */
export interface Provider {
  id: number;
  name: string;
  kind: string;
  baseUrl: string;
  enabled: boolean;
  isDefault: boolean;
  hasKey: boolean;
  keyHint: string;
  models: ProviderModel[];
}

export interface ProvidersResponse {
  providers: Provider[];
  defaultProviderId: number | null;
  defaultModelId: number | null;
}

/** 提交的模型配置；`id` 省略表示新增 */
export interface ProviderModelInput {
  id?: number;
  name: string;
  displayName: string;
  contextLength: number;
  maxOutputTokens: number;
  supportsImages: boolean;
  isDefault: boolean;
}

/** 提交的服务商配置；`apiKey` 省略表示保持原密钥 */
export interface ProviderInput {
  name: string;
  kind: string;
  baseUrl: string;
  apiKey?: string;
  enabled: boolean;
  models: ProviderModelInput[];
}

/** 连通性测试请求；带 providerId 时其余字段为可选覆盖 */
export interface ProviderTestPayload {
  providerId?: number;
  kind?: string;
  baseUrl?: string;
  apiKey?: string;
  model?: string;
}

export interface ProviderTestResponse {
  ok: boolean;
  reply: string;
  provider: string;
  model: string;
  elapsedMs: number;
}

// ===== 分析智能体 =====

/** 内置工具说明 */
export interface AgentToolInfo {
  name: string;
  description: string;
}

/** GET /api/agent/status */
export interface AgentStatusResponse {
  ready: boolean;
  providerId: number | null;
  providerName: string | null;
  providerKind: string | null;
  modelId: number | null;
  modelName: string | null;
  modelDisplayName: string | null;
  contextLength: number | null;
  maxOutputTokens: number | null;
  supportsImages: boolean | null;
  toolCount: number;
  tools: AgentToolInfo[];
  systemPromptManaged: boolean;
  readyReason: string | null;
}

/** 一次工具调用记录 */
export interface AgentToolCall {
  name: string;
  args: unknown;
  ok: boolean;
  resultPreview: string;
  elapsedMs: number;
}

/** 随提问附带的数据范围（用户在分析页正在查看的服务与区间） */
export interface AgentScope {
  service?: string;
  startMs?: number;
  endMs?: number;
}

/** 思考等级（与 rig 的 Effort 一致） */
export type ReasoningEffort = "minimal" | "low" | "medium" | "high" | "xhigh" | "max";

export interface AgentChatPayload {
  conversationId?: string;
  message: string;
  scope?: AgentScope;
  /** 省略时由服务端默认；仅对支持该参数的模型生效 */
  reasoningEffort?: ReasoningEffort;
}

// ===== 日志 =====

/** GET /api/logs 返回的单条日志 */
export interface LogDto {
  id: number;
  service: string;
  /** 毫秒时间戳 */
  timestamp: number;
  /** 毫秒时间戳（采集观测时间） */
  observedTimestamp: number;
  /** 归一化级别：TRACE / DEBUG / INFO / WARN / ERROR / FATAL / UNSPECIFIED */
  severity: string;
  severityNumber: number;
  /** 源头原始级别文本 */
  severityText: string;
  body: string;
  traceId: string;
  spanId: string;
  scope: string;
  attributes: Record<string, string>;
}

/** GET /api/logs 查询参数 */
export interface LogQuery {
  service: string;
  start?: number;
  end?: number;
  /** 归一化级别（多值 OR） */
  severity?: string[];
  /** 正文模糊匹配 */
  q?: string;
  /** Trace ID（精确） */
  traceId?: string;
  /** `key:value`，可重复：同 key 多值 OR，不同 key AND */
  attr?: string[];
  order?: "asc" | "desc";
  limit?: number;
}

export interface LogsResponse {
  logs: LogDto[];
  truncated: boolean;
}

export interface LogServicesResponse {
  services: string[];
}

/** 流式问答事件（与后端 `AgentStreamEvent` 一一对应） */
export type AgentStreamEvent =
  | { type: "start"; conversationId: string; provider: string; model: string }
  | { type: "reasoning"; text: string }
  | { type: "delta"; text: string }
  | { type: "toolStarted"; name: string; args: unknown }
  | { type: "tool"; record: AgentToolCall }
  | {
      type: "done";
      conversationId: string;
      reply: string;
      provider: string;
      model: string;
      elapsedMs: number;
      inputTokens: number | null;
      outputTokens: number | null;
      totalTokens: number | null;
      reasoningTokens: number | null;
      toolCalls: AgentToolCall[];
    }
  | { type: "error"; message: string };

/** POST /api/agent/chat */
export interface AgentChatResponse {
  conversationId: string;
  reply: string;
  provider: string;
  model: string;
  elapsedMs: number;
  inputTokens: number | null;
  outputTokens: number | null;
  totalTokens: number | null;
  reasoningTokens: number | null;
  toolCalls: AgentToolCall[];
}
