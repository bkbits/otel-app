import { computed, reactive, shallowRef, watch } from "vue";
import {
  flattenRecords,
  sampleTrace,
  seedService,
  services,
  type ServiceName,
  type TelemetryRecord,
} from "./sample";

export interface RecordFilters {
  target: string | undefined;
  operation: string | undefined;
  type: "all" | TelemetryRecord["type"];
  attributes: Record<string, string[]>;
}

export function useTelemetry() {
  const startedAt = Date.now();
  const samples = shallowRef(
    new Map(services.map((service) => [service, seedService(service, startedAt)])),
  );
  const service = shallowRef<ServiceName>(services[0]);
  const minutes = shallowRef(15);
  const start = shallowRef(startedAt - minutes.value * 60_000);
  const end = shallowRef(startedAt);
  const live = shallowRef(false);
  const filters = reactive<RecordFilters>({
    target: "",
    operation: "",
    type: "all",
    attributes: {},
  });
  const ascending = shallowRef(false);
  let index = 95;

  const roots = computed(() =>
    (samples.value.get(service.value) ?? []).filter(
      ({ timestamp }) => timestamp >= start.value && timestamp <= end.value,
    ),
  );
  const available = computed(() => flattenRecords(roots.value));
  const hasFilters = computed(() =>
    Boolean(
      filters.target?.trim() ||
      filters.operation?.trim() ||
      filters.type !== "all" ||
      Object.keys(filters.attributes).length,
    ),
  );

  function clearFilters() {
    filters.target = "";
    filters.operation = "";
    filters.type = "all";
    filters.attributes = {};
  }

  function setService(value: ServiceName) {
    if (service.value === value) return;
    service.value = value;
    clearFilters();
  }

  function setRange(value: number) {
    minutes.value = value;
    end.value = Date.now();
    start.value = end.value - value * 60_000;
  }

  watch(live, (enabled, _previous, onCleanup) => {
    if (!enabled) return;
    const timer = window.setInterval(() => {
      const timestamp = Date.now();
      end.value = timestamp;
      index++;
      samples.value = new Map(
        services.map((name) => [
          name,
          [...(samples.value.get(name) ?? []), sampleTrace(name, timestamp, index)],
        ]),
      );
    }, 4000);
    onCleanup(() => window.clearInterval(timer));
  });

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

  const records = computed(() => {
    const direction = ascending.value ? 1 : -1;
    function prune(record: TelemetryRecord): TelemetryRecord | undefined {
      const children = record.children
        ?.map(prune)
        .filter((child) => child !== undefined)
        .sort((a, b) => (a.timestamp - b.timestamp) * direction);
      if (!matched.value.has(record.id) && !children?.length) return undefined;
      return { ...record, children };
    }
    return roots.value
      .map(prune)
      .filter((record) => record !== undefined)
      .sort((a, b) => (a.timestamp - b.timestamp) * direction);
  });
  const matches = computed(() => available.value.filter((record) => matched.value.has(record.id)));
  const summary = computed(() => {
    const spans = matches.value.filter((record) => record.type === "span");
    const durations = spans.map((record) => record.duration ?? 0).sort((a, b) => a - b);
    return {
      spans: spans.length,
      events: matches.value.length - spans.length,
      errors: matches.value.filter((record) => record.attributes["otel.status_code"] === "ERROR")
        .length,
      p95: durations[Math.ceil(durations.length * 0.95) - 1],
    };
  });

  return {
    service,
    minutes,
    start,
    end,
    live,
    filters,
    ascending,
    available,
    records,
    matched,
    summary,
    hasFilters,
    clearFilters,
    setService,
    setRange,
  };
}
