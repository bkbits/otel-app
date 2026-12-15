import { computed, ref, shallowRef, watch } from "vue";
import { defineStore } from "pinia";
import { fetchLogServices, fetchLogs } from "@/api";
import type { LogDto } from "@/api/types";
import { presetDuration } from "./telemetry";

/** 单次拉取的日志条数（后端默认 1000，上限 5000） */
const LOG_LIMIT = 1000;
/** WebSocket 断线重连间隔 */
const RECONNECT_DELAY = 3000;
/** 默认时间预设 */
const DEFAULT_PRESET = "15m";

interface LogsPush {
  type: "logs";
  service: string;
  logs: LogDto[];
}

function isLogsPush(message: unknown): message is LogsPush {
  if (typeof message !== "object" || message === null) return false;
  const value = message as { type?: unknown; service?: unknown; logs?: unknown };
  return value.type === "logs" && typeof value.service === "string" && Array.isArray(value.logs);
}

export const useLogsStore = defineStore("logs", () => {
  const services = ref<string[]>([]);
  const service = ref("");
  /** 当前结果（按时间倒序） */
  const logs = shallowRef<LogDto[]>([]);
  /** 当前固定时间预设；自定义区间时为空字符串 */
  const preset = ref(DEFAULT_PRESET);
  const end = ref(Date.now());
  const start = ref(end.value - (presetDuration(DEFAULT_PRESET) ?? 15 * 60_000));
  /** 选中的归一化级别（多选） */
  const severity = ref<string[]>([]);
  /** 正文关键词 */
  const query = ref("");
  /** Trace ID（精确） */
  const traceId = ref("");
  const loading = ref(false);
  const truncated = ref(false);
  const live = ref(false);

  const hasFilters = computed(
    () => severity.value.length > 0 || Boolean(query.value.trim()) || Boolean(traceId.value.trim()),
  );

  let sequence = 0;

  async function loadLogs() {
    const request = ++sequence;
    if (!service.value) {
      logs.value = [];
      truncated.value = false;
      loading.value = false;
      return;
    }
    loading.value = true;
    try {
      const result = await fetchLogs({
        service: service.value,
        start: start.value,
        end: end.value,
        severity: severity.value.length ? severity.value : undefined,
        q: query.value.trim() || undefined,
        traceId: traceId.value.trim() || undefined,
        order: "desc",
        limit: LOG_LIMIT,
      });
      if (request !== sequence) return;
      logs.value = result.logs;
      truncated.value = result.truncated;
    } catch (error) {
      if (request === sequence) console.error("加载日志失败", error);
    } finally {
      if (request === sequence) loading.value = false;
    }
  }

  async function loadServices() {
    try {
      const list = await fetchLogServices();
      services.value = list;
      if (!service.value || !list.includes(service.value)) service.value = list[0] ?? "";
    } catch (error) {
      console.error("加载日志服务列表失败", error);
    }
  }

  function clearFilters() {
    severity.value = [];
    query.value = "";
    traceId.value = "";
  }

  function setService(value: string) {
    if (service.value === value) return;
    service.value = value;
    clearFilters();
    void loadLogs();
  }

  /** 应用固定时间预设：结束时间取当前时间，并同步到时间区间 */
  function applyPreset(key: string) {
    const ms = presetDuration(key);
    if (ms === undefined) return;
    preset.value = key;
    end.value = Date.now();
    start.value = end.value - ms;
    void loadLogs();
  }

  /** 应用自定义时间区间，此后不再属于任何固定预设 */
  function setRange(from: number, to: number) {
    if (!Number.isFinite(from) || !Number.isFinite(to) || to <= from) return;
    preset.value = "";
    start.value = from;
    end.value = to;
    void loadLogs();
  }

  async function initialize() {
    await loadServices();
    await loadLogs();
  }

  /** 推送日志是否命中当前客户端筛选条件（时间区间固定，新日志直接追加，不按时间过滤） */
  function matchesFilters(log: LogDto) {
    if (severity.value.length && !severity.value.includes(log.severity)) return false;
    const keyword = query.value.trim().toLowerCase();
    if (keyword && !log.body.toLowerCase().includes(keyword)) return false;
    const trace = traceId.value.trim().toLowerCase();
    if (trace && log.traceId.toLowerCase() !== trace) return false;
    return true;
  }

  // 自动刷新：WebSocket 推送增量日志，断线 3 秒后重连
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
        if (!isLogsPush(message)) return; // ping / records 等消息忽略
        if (message.service !== service.value) return;
        const known = new Set(logs.value.map((log) => log.id));
        const incoming = message.logs.filter((log) => !known.has(log.id) && matchesFilters(log));
        if (!incoming.length) return;
        logs.value = [...incoming, ...logs.value];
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
    logs,
    preset,
    start,
    end,
    severity,
    query,
    traceId,
    loading,
    truncated,
    live,
    hasFilters,
    initialize,
    loadLogs,
    loadServices,
    setService,
    clearFilters,
    applyPreset,
    setRange,
  };
});
