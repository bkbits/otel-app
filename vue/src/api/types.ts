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
