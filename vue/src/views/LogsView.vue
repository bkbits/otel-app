<script setup lang="ts">
import { computed, onMounted, onScopeDispose, shallowRef, watch } from "vue";
import { Button, DateRangePicker, Input, Select, Switch } from "antdv-next";
import { Clock3, FileText, Radio, RotateCcw, SearchX, Server } from "@lucide/vue";
import dayjs, { type Dayjs } from "dayjs";
import LogDetails from "@/components/LogDetails.vue";
import LogTable from "@/components/LogTable.vue";
import { useLogsStore } from "@/stores/logs";
import { TIME_PRESETS } from "@/stores/telemetry";
import type { LogDto } from "@/api/types";

const store = useLogsStore();

onMounted(() => store.initialize());

const detailOpen = shallowRef(false);
const selected = shallowRef<LogDto>();

function showLog(log: LogDto) {
  selected.value = log;
  detailOpen.value = true;
}

const serviceModel = computed({
  get: () => store.service,
  set: (value: string) => store.setService(value),
});
const serviceOptions = computed(() => store.services.map((value) => ({ value, label: value })));
const presetModel = computed<string | undefined>({
  get: () => store.preset || undefined,
  set: (value) => {
    if (typeof value === "string" && value) store.applyPreset(value);
  },
});
const presetOptions = TIME_PRESETS.map((item) => ({ value: item.key, label: item.label }));
const rangeModel = computed<[Dayjs, Dayjs]>(() => [dayjs(store.start), dayjs(store.end)]);
const severityOptions = ["TRACE", "DEBUG", "INFO", "WARN", "ERROR", "FATAL"].map((value) => ({
  value,
  label: value,
}));

/** 时间区间手动变化即视为自定义区间 */
function setRange(value: Dayjs[] | null) {
  const [from, to] = value ?? [];
  if (!from || !to) return;
  store.setRange(from.valueOf(), to.valueOf());
}

/** 关键词与 Trace ID 输入防抖 300ms 后查询 */
let filterTimer: number | undefined;
function reloadSoon() {
  window.clearTimeout(filterTimer);
  filterTimer = window.setTimeout(() => void store.loadLogs(), 300);
}
watch([() => store.query, () => store.traceId], reloadSoon);
watch(
  () => store.severity,
  () => void store.loadLogs(),
  { deep: true },
);
onScopeDispose(() => window.clearTimeout(filterTimer));
</script>

<template>
  <main class="workspace logs-workspace">
    <section class="page-heading" aria-labelledby="logs-title">
      <h1 id="logs-title">日志查看</h1>
      <div class="time-controls">
        <label class="time-select" for="log-range"
          ><Clock3 :size="16" /><span class="sr-only">时间预设</span>
          <Select
            id="log-range"
            v-model:value="presetModel"
            :options="presetOptions"
            :virtual="false"
            variant="borderless"
            placeholder="自定义区间"
          />
        </label>
        <div class="time-range">
          <span class="sr-only">时间区间</span>
          <DateRangePicker
            id="log-time-range"
            :value="rangeModel"
            :default-picker-value="rangeModel"
            show-time
            format="YYYY-MM-DD HH:mm:ss"
            :allow-clear="false"
            :placeholder="['起始时间', '结束时间']"
            @update:value="setRange"
          />
        </div>
        <div class="live-control" :class="{ running: store.live }">
          <Radio :size="16" /><label for="log-live-switch">自动刷新</label
          ><Switch
            id="log-live-switch"
            v-model:checked="store.live"
            size="small"
            aria-label="自动刷新"
          />
        </div>
      </div>
    </section>
    <section class="surface filters" aria-label="日志筛选">
      <div class="filter-field service-field">
        <label for="log-service"><Server :size="14" />服务</label>
        <Select
          id="log-service"
          v-model:value="serviceModel"
          :options="serviceOptions"
          :virtual="false"
          placeholder="暂无日志服务"
        />
      </div>
      <div class="filter-field severity-field">
        <label for="log-severity"><Radio :size="14" />级别</label>
        <Select
          id="log-severity"
          v-model:value="store.severity"
          mode="multiple"
          :options="severityOptions"
          :virtual="false"
          :max-tag-count="'responsive'"
          placeholder="全部级别"
          allow-clear
        />
      </div>
      <div class="filter-field">
        <label for="log-query"><FileText :size="14" />关键词</label>
        <Input
          id="log-query"
          v-model:value="store.query"
          placeholder="日志内容模糊匹配"
          allow-clear
        />
      </div>
      <div class="filter-field">
        <label for="log-trace">Trace ID</label>
        <Input
          id="log-trace"
          v-model:value="store.traceId"
          class="mono"
          placeholder="精确匹配 Trace ID"
          allow-clear
        />
      </div>
      <Button class="reset" :disabled="!store.hasFilters" @click="store.clearFilters">
        <template #icon><RotateCcw :size="14" /></template>重置筛选
      </Button>
    </section>
    <section class="surface log-surface" aria-labelledby="log-records-title">
      <div class="log-header">
        <div class="log-title">
          <h2 id="log-records-title">日志记录</h2>
          <span class="log-count mono" title="当前显示条数">{{ store.logs.length }} 条</span>
          <span v-if="store.truncated" class="truncated"
            >仅显示最近 {{ store.logs.length }} 条</span
          >
          <span v-if="store.loading" class="loading">加载中…</span>
        </div>
      </div>
      <LogTable v-if="store.logs.length" :logs="store.logs" @select="showLog" />
      <div v-else class="empty-table">
        <SearchX :size="27" /><strong>没有匹配的日志</strong
        ><span>调整筛选条件或扩大时间范围。</span>
      </div>
    </section>
    <LogDetails v-if="selected" v-model="detailOpen" :key="selected.id" :log="selected" />
  </main>
</template>

<style scoped>
:global(#app:has(.logs-workspace)) {
  min-width: 800px;
}
.workspace {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  height: calc(max(600px, 100dvh) - var(--topbar-height));
  gap: 8px;
  padding: 8px var(--page-gutter) 10px;
  overflow: clip;
}
.page-heading {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px 12px;
}
h1 {
  font-size: 22px;
  letter-spacing: -0.45px;
  margin: 0;
  line-height: 1.2;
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
.time-range :deep(.ant-picker) {
  width: 348px;
  min-height: 34px;
  border-radius: 7px;
}
.live-control.running {
  color: #116d72;
  background: #edf9f6;
  border-color: #bcddd8;
}
.filters {
  display: grid;
  grid-template-columns: minmax(146px, 1fr) minmax(180px, 1.2fr) minmax(190px, 1.4fr) minmax(
      190px,
      1.4fr
    ) auto;
  align-items: end;
  gap: 10px;
  padding: 5px 10px 7px;
}
.filter-field {
  display: grid;
  gap: 2px;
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
.log-surface {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  min-height: 0;
  overflow: clip;
}
.log-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 46px;
  padding: 9px 14px;
}
.log-title {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}
h2 {
  margin: 0;
  font-size: 15px;
}
.log-count {
  color: #526b83;
  background: #edf3f9;
  border-radius: 5px;
  padding: 2px 7px;
  font-size: 11px;
}
.truncated {
  color: #8a5a10;
  background: #fdf3e2;
  border-radius: 5px;
  padding: 2px 7px;
  font-size: 11px;
}
.loading {
  color: var(--muted);
  font-size: 11px;
}
.empty-table {
  min-height: 170px;
  display: grid;
  justify-items: center;
  align-content: center;
  gap: 7px;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 13px;
}
.empty-table strong {
  color: var(--ink);
}
@media (width < 870px) {
  h1 {
    font-size: 18px;
  }
  .time-controls {
    gap: 5px;
  }
  .time-select,
  .live-control {
    padding-inline: 7px;
  }
  .time-select > svg,
  .live-control > svg {
    display: none;
  }
}
</style>
