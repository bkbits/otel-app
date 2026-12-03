import { computed, reactive, ref, shallowRef, watch } from "vue";
import { defineStore } from "pinia";
import {
  deleteData,
  fetchAttributeKeys,
  fetchAttributeValues,
  fetchRecords,
  fetchServices,
  suggest,
} from "@/api";
import type {
  DeletePayload,
  RecordDto,
  RecordFilters,
  SuggestField,
  TelemetryRecord,
} from "@/api/types";

export type { RecordFilters, TelemetryRecord } from "@/api/types";

/** 单次拉取的记录条数（后端默认 1000，上限 5000） */
const RECORD_LIMIT = 1000;
/** WebSocket 断线重连间隔 */
const RECONNECT_DELAY = 3000;

interface RecordsPush {
  type: "records";
  service: string;
  records: RecordDto[];
}

/** 后端扁平记录 → 前端记录模型 */
function toRecord(dto: RecordDto): TelemetryRecord {
  return {
    id: String(dto.id),
    traceId: dto.traceId,
    spanId: dto.spanId || undefined,
    parentId: dto.parentId || undefined,
    timestamp: dto.timestamp,
    type: dto.type,
    target: dto.target,
    operation: dto.operation,
    duration: dto.duration ?? undefined,
    statusCode: dto.statusCode || undefined,
    attributes: dto.attributes ?? {},
  };
}

function isRecordsPush(message: unknown): message is RecordsPush {
  if (typeof message !== "object" || message === null) return false;
  const value = message as { type?: unknown; service?: unknown; records?: unknown };
  return (
    value.type === "records" && typeof value.service === "string" && Array.isArray(value.records)
  );
}

/**
 * 扁平记录组装成树：按 parentId（对应 spanId，其次 id）找父节点，找不到的作为根；
 * 同层按 timestamp、id 升序。自引用节点会退化为根，环形父子关系不会进入任何根子树。
 */
function buildTree(records: readonly TelemetryRecord[]): TelemetryRecord[] {
  const byId = new Map<string, TelemetryRecord>();
  const bySpanId = new Map<string, TelemetryRecord>();
  for (const record of records) {
    const node: TelemetryRecord = { ...record, children: [] };
    byId.set(node.id, node);
    // 只有 span 定义 spanId 命名空间：event 的 spanId 指向所属 span，
    // 若注册为父节点候选会抢占有同名 span 的子节点，破坏调用树。
    if (node.spanId && node.type === "span") bySpanId.set(node.spanId, node);
  }

  const roots: TelemetryRecord[] = [];
  for (const node of byId.values()) {
    const parent = node.parentId
      ? (bySpanId.get(node.parentId) ?? byId.get(node.parentId))
      : undefined;
    if (parent && parent !== node) parent.children?.push(node);
    else roots.push(node);
  }

  const compare = (a: TelemetryRecord, b: TelemetryRecord) =>
    a.timestamp - b.timestamp || a.id.localeCompare(b.id);
  const sortDeep = (nodes: TelemetryRecord[]) => {
    nodes.sort(compare);
    for (const node of nodes) {
      if (node.children?.length) sortDeep(node.children);
      else delete node.children;
    }
  };
  sortDeep(roots);
  return roots;
}

export const useTelemetryStore = defineStore("telemetry", () => {
  const services = ref<string[]>([]);
  const service = ref("");
  /** 当前结果（后端返回的扁平记录） */
  const flat = shallowRef<TelemetryRecord[]>([]);
  const filters = reactive<RecordFilters>({
    target: "",
    operation: "",
    type: "all",
    attributes: {},
  });
  const ascending = ref(false);
  const live = ref(false);
  const minutes = ref(15);
  const end = ref(Date.now());
  const start = ref(end.value - minutes.value * 60_000);
  const loading = ref(false);
  const truncated = ref(false);
  const attributeKeys = ref<string[]>([]);
  const attributeValues = ref<Record<string, string[]>>({});

  const tree = computed(() => buildTree(flat.value));
  const available = computed(() => flat.value);
  const hasFilters = computed(() =>
    Boolean(
      filters.target?.trim() ||
      filters.operation?.trim() ||
      filters.type !== "all" ||
      Object.keys(filters.attributes).length,
    ),
  );

  const matched = computed(() => {
    const target = filters.target?.trim().toLowerCase() ?? "";
    const operation = filters.operation?.trim().toLowerCase() ?? "";
    const attributes = Object.entries(filters.attributes);
    return new Set(
      available.value
        .filter(
          (record) =>
            record.target.toLowerCase().includes(target) &&
            record.operation.toLowerCase().includes(operation) &&
            (filters.type === "all" || record.type === filters.type) &&
            attributes.every(([key, values]) => values.includes(record.attributes[key] ?? "")),
        )
        .map((record) => record.id),
    );
  });

  /** 树形记录：只保留命中筛选的节点及其祖先，同层按当前排序方向 */
  const records = computed(() => {
    const direction = ascending.value ? 1 : -1;
    const prune = (record: TelemetryRecord): TelemetryRecord | undefined => {
      const children = record.children
        ?.map(prune)
        .filter((child) => child !== undefined)
        .sort((a, b) => (a.timestamp - b.timestamp) * direction);
      if (!matched.value.has(record.id) && !children?.length) return undefined;
      return { ...record, children };
    };
    return tree.value
      .map(prune)
      .filter((record) => record !== undefined)
      .sort((a, b) => (a.timestamp - b.timestamp) * direction);
  });

  const summary = computed(() => {
    const hits = available.value.filter((record) => matched.value.has(record.id));
    const spans = hits.filter((record) => record.type === "span");
    const durations = spans.map((record) => record.duration ?? 0).sort((a, b) => a - b);
    return {
      spans: spans.length,
      events: hits.length - spans.length,
      errors: hits.filter(
        (record) =>
          record.statusCode === "ERROR" || record.attributes["otel.status_code"] === "ERROR",
      ).length,
      p95: durations[Math.ceil(durations.length * 0.95) - 1],
    };
  });

  async function loadServices() {
    try {
      const list = await fetchServices();
      services.value = list;
      if (!service.value || !list.includes(service.value)) service.value = list[0] ?? "";
    } catch (error) {
      console.error("加载服务列表失败", error);
    }
  }

  async function loadRecords() {
    if (!service.value) {
      flat.value = [];
      truncated.value = false;
      return;
    }
    loading.value = true;
    try {
      const result = await fetchRecords({
        service: service.value,
        start: start.value,
        end: end.value,
        order: "desc",
        limit: RECORD_LIMIT,
      });
      flat.value = result.records.map(toRecord);
      truncated.value = result.truncated;
    } catch (error) {
      console.error("加载记录失败", error);
    } finally {
      loading.value = false;
    }
  }

  async function loadAttributeKeys() {
    if (!service.value) {
      attributeKeys.value = [];
      return;
    }
    try {
      attributeKeys.value = await fetchAttributeKeys({
        service: service.value,
        start: start.value,
        end: end.value,
      });
    } catch (error) {
      console.error("加载属性键失败", error);
    }
  }

  async function loadAttributeValues(key: string) {
    if (!service.value || !key) return;
    try {
      const values = await fetchAttributeValues({
        service: service.value,
        key,
        start: start.value,
        end: end.value,
      });
      attributeValues.value = { ...attributeValues.value, [key]: values };
    } catch (error) {
      console.error("加载属性值失败", error);
    }
  }

  async function search(field: SuggestField, q: string) {
    if (!service.value) return [];
    try {
      return await suggest(field, q, {
        service: service.value,
        start: start.value,
        end: end.value,
      });
    } catch (error) {
      console.error("加载候选项失败", error);
      return [];
    }
  }

  function searchTargets(q: string) {
    return search("target", q);
  }

  function searchOperations(q: string) {
    return search("operation", q);
  }

  function clearFilters() {
    filters.target = "";
    filters.operation = "";
    filters.type = "all";
    filters.attributes = {};
  }

  function setService(value: string) {
    if (service.value === value) return;
    service.value = value;
    clearFilters();
    attributeValues.value = {};
    void loadRecords();
    void loadAttributeKeys();
  }

  function setRange(value: number) {
    minutes.value = value;
    end.value = Date.now();
    start.value = end.value - value * 60_000;
    void loadRecords();
    void loadAttributeKeys();
  }

  async function refresh() {
    await loadRecords();
  }

  /** 删除数据：成功后刷新服务、记录与属性筛选 */
  async function removeData(payload: DeletePayload): Promise<number> {
    const deleted = await deleteData(payload);
    await loadServices();
    await loadRecords();
    attributeValues.value = {};
    await loadAttributeKeys();
    return deleted;
  }

  async function initialize() {
    await loadServices();
    await loadRecords();
    await loadAttributeKeys();
  }

  // 自动刷新：WebSocket 推送增量记录，断线 3 秒后重连
  let socket: WebSocket | null = null;
  let reconnectTimer: number | null = null;

  function disconnectLive() {
    if (reconnectTimer !== null) {
      window.clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    const current = socket;
    socket = null;
    current?.close();
  }

  function connectLive() {
    const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
    try {
      const current = new WebSocket(`${protocol}//${window.location.host}/api/ws`);
      socket = current;
      current.onmessage = (event) => {
        if (typeof event.data !== "string") return;
        let message: unknown;
        try {
          message = JSON.parse(event.data);
        } catch {
          return;
        }
        if (!isRecordsPush(message)) return; // ping 等消息忽略
        if (message.service !== service.value) return;
        const known = new Set(flat.value.map((record) => record.id));
        const incoming = message.records.map(toRecord).filter((record) => !known.has(record.id));
        if (!incoming.length) return;
        flat.value = [...flat.value, ...incoming];
      };
      current.onclose = () => {
        if (socket === current) socket = null;
        if (!live.value) return;
        reconnectTimer = window.setTimeout(() => {
          reconnectTimer = null;
          connectLive();
        }, RECONNECT_DELAY);
      };
    } catch (error) {
      console.error("建立 WebSocket 连接失败", error);
    }
  }

  watch(live, (enabled) => {
    if (enabled) connectLive();
    else disconnectLive();
  });

  return {
    services,
    service,
    records,
    available,
    matched,
    summary,
    hasFilters,
    filters,
    ascending,
    live,
    minutes,
    start,
    end,
    loading,
    truncated,
    attributeKeys,
    attributeValues,
    initialize,
    loadServices,
    loadRecords,
    setService,
    setRange,
    refresh,
    clearFilters,
    loadAttributeKeys,
    loadAttributeValues,
    searchTargets,
    searchOperations,
    removeData,
  };
});
