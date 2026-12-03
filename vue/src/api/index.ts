import { http } from "./http";
import type {
  AttributeKeysResponse,
  AttributeRangeQuery,
  AttributeValueQuery,
  AttributeValuesResponse,
  Credentials,
  DeletePayload,
  DeleteResponse,
  LoginResponse,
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
