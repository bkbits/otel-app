<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { AutoComplete, Button, Select, Switch } from "antdv-next";
import { Clock3, Radio, RotateCcw, Server } from "@lucide/vue";
import AttributeFilters from "@/components/AttributeFilters.vue";
import TelemetryOverview from "@/components/TelemetryOverview.vue";
import TelemetryTable from "@/components/TelemetryTable.vue";
import TraceDetails from "@/components/TraceDetails.vue";
import TracePerformance from "@/components/TracePerformance.vue";
import { services, type ServiceName, type TelemetryRecord } from "@/telemetry/sample";
import { useTelemetry } from "@/telemetry/useTelemetry";

const {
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
} = useTelemetry();
const selection = shallowRef<{ record: TelemetryRecord; root: TelemetryRecord }>();
const detailOpen = shallowRef(false);
const activeTraceId = shallowRef<string>();
const performanceTraces = computed(() => {
  const visible = new Set(records.value.map((record) => record.traceId));
  return available.value
    .filter((record) => record.type === "span" && !record.parentId && visible.has(record.traceId))
    .sort((a, b) => b.timestamp - a.timestamp);
});
const serviceModel = computed({
  get: () => service.value,
  set: (value: ServiceName) => setService(value),
});
const rangeModel = computed({ get: () => minutes.value, set: (value: number) => setRange(value) });
const serviceOptions = services.map((value) => ({ value, label: value }));
const rangeOptions = [5, 15, 30, 60, 120].map((value) => ({
  value,
  label: value === 120 ? "过去 2 小时" : `过去 ${value} 分钟`,
}));
const typeOptions = [
  { value: "all", label: "全部类型" },
  { value: "span", label: "span" },
  { value: "event", label: "event" },
];

function suggestions(field: "target" | "operation") {
  const search = (filters[field] ?? "").trim().toLowerCase();
  return [...new Set(available.value.map((record) => record[field]))]
    .sort()
    .filter((value) => value.toLowerCase().includes(search))
    .map((value) => ({ value, label: value }));
}
const targets = computed(() => suggestions("target"));
const operations = computed(() => suggestions("operation"));
const filterKey = computed(() => (hasFilters.value ? JSON.stringify(filters) : ""));

function showRecord(record: TelemetryRecord) {
  const root =
    available.value.find((entry) => entry.traceId === record.traceId && !entry.parentId) ?? record;
  selection.value = { record, root };
  if (root.type === "span") activeTraceId.value = root.traceId;
  detailOpen.value = true;
}
</script>

<template>
  <main class="workspace">
    <section class="page-heading" aria-labelledby="page-title">
      <div>
        <h1 id="page-title">追踪分析</h1>
        <p>按服务查看 Span、Event 和调用链。</p>
      </div>
      <div class="time-controls">
        <label class="time-select" for="range"
          ><Clock3 :size="16" /><span class="sr-only">时间范围</span>
          <Select
            id="range"
            v-model:value="rangeModel"
            :options="rangeOptions"
            :virtual="false"
            variant="borderless"
          />
        </label>
        <div class="live-control" :class="{ running: live }">
          <Radio :size="16" /><label for="live-switch">自动刷新</label
          ><Switch id="live-switch" v-model:checked="live" size="small" aria-label="自动刷新" />
        </div>
      </div>
    </section>
    <section class="surface filters" aria-label="记录筛选">
      <div class="filter-field service-field">
        <label for="service"><Server :size="14" />服务</label>
        <Select
          id="service"
          v-model:value="serviceModel"
          :options="serviceOptions"
          :virtual="false"
        />
      </div>
      <div class="filter-field">
        <label for="target">模块</label>
        <AutoComplete
          id="target"
          v-model:value="filters.target"
          :options="targets"
          :show-search="{ filterOption: false }"
          placeholder="模糊匹配 target"
          allow-clear
        />
      </div>
      <div class="filter-field">
        <label for="operation">操作名</label>
        <AutoComplete
          id="operation"
          v-model:value="filters.operation"
          :options="operations"
          :show-search="{ filterOption: false }"
          placeholder="模糊匹配 operation_name"
          allow-clear
        />
      </div>
      <div class="filter-field">
        <label for="type">类型</label>
        <Select id="type" v-model:value="filters.type" :options="typeOptions" :virtual="false" />
      </div>
      <Button class="reset" :disabled="!hasFilters" @click="clearFilters">
        <template #icon><RotateCcw :size="14" /></template>重置筛选
      </Button>
    </section>
    <div class="workspace-grid">
      <AttributeFilters :key="service" v-model="filters.attributes" :records="available" />
      <div class="content">
        <TelemetryOverview :start="start" :end="end" :summary="summary" />
        <TracePerformance
          :traces="performanceTraces"
          :active-id="activeTraceId"
          @select="activeTraceId = $event"
        />
        <TelemetryTable
          :records="records"
          :matched="matched"
          :ascending="ascending"
          :filter-key="filterKey"
          @sort="ascending = !ascending"
          @select="showRecord"
        />
      </div>
    </div>
    <TraceDetails
      v-if="selection"
      v-model="detailOpen"
      :key="selection.record.id"
      :record="selection.record"
      :root="selection.root"
    />
  </main>
</template>

<style scoped>
.workspace {
  margin: 0 auto;
  max-width: 1512px;
  padding: 28px 36px 42px;
}
.page-heading {
  display: flex;
  justify-content: space-between;
  align-items: end;
  gap: 14px;
  margin-bottom: 19px;
}
h1 {
  font-size: 28px;
  letter-spacing: -0.45px;
  margin: 0;
  line-height: 1.2;
}
p {
  color: var(--muted);
  margin: 7px 0 0;
  font-size: 13px;
}
.time-controls {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
.time-select,
.live-control {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 34px;
  border-radius: 7px;
  background: white;
  border: 1px solid var(--line);
  color: #4a6784;
  padding: 0 10px;
  white-space: nowrap;
  font-size: 13px;
}
.time-select {
  gap: 0;
  padding-right: 4px;
}
.time-select > :deep(.ant-select) {
  min-width: 122px;
}
.live-control.running {
  color: #116d72;
  background: #edf9f6;
  border-color: #bcddd8;
}
.filters {
  display: grid;
  grid-template-columns: minmax(146px, 1fr) minmax(138px, 1fr) minmax(175px, 1.25fr) minmax(
      104px,
      0.65fr
    ) auto;
  align-items: end;
  gap: 14px;
  padding: 13px 15px 15px;
  margin-bottom: 16px;
}
.filter-field {
  display: grid;
  gap: 5px;
  min-width: 0;
}
.filter-field label {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  font-weight: 600;
  color: #526b84;
}
.filter-field :deep(.ant-select) {
  width: 100%;
}
.service-field :deep(.ant-select) {
  font-family: var(--mono);
}
.workspace-grid {
  display: grid;
  grid-template-columns: 233px minmax(0, 1fr);
  gap: 16px;
}
.content {
  display: grid;
  align-content: start;
  min-width: 0;
  gap: 14px;
}
@media (max-width: 940px) {
  .workspace {
    padding: 22px 20px 30px;
  }
  .workspace-grid {
    grid-template-columns: 201px minmax(0, 1fr);
    gap: 12px;
  }
  .filters {
    gap: 9px;
  }
}
@media (max-width: 740px) {
  .workspace {
    padding: 20px 13px 30px;
  }
  .page-heading {
    flex-wrap: wrap;
  }
  .filters {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .workspace-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .content {
    grid-row: 1;
  }
}
</style>
