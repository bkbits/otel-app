<script setup lang="ts">
import { computed, onMounted, onScopeDispose, shallowRef, watch } from "vue";
import {
  AutoComplete,
  Button,
  DatePicker,
  DateRangePicker,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Switch,
  message,
} from "antdv-next";
import { Clock3, Radio, RotateCcw, Server, Trash2 } from "@lucide/vue";
import dayjs, { type Dayjs } from "dayjs";
import AttributeFilters from "@/components/AttributeFilters.vue";
import TelemetryOverview from "@/components/TelemetryOverview.vue";
import TelemetryTable from "@/components/TelemetryTable.vue";
import TraceDetails from "@/components/TraceDetails.vue";
import TracePerformance from "@/components/TracePerformance.vue";
import { TIME_PRESETS, useTelemetryStore, type TelemetryRecord } from "@/stores/telemetry";

const store = useTelemetryStore();

onMounted(() => store.initialize());

const selection = shallowRef<{ record: TelemetryRecord; root: TelemetryRecord }>();
const detailOpen = shallowRef(false);
const activeTraceId = shallowRef<string>();
const performanceTraces = computed(() => {
  const visible = new Set(store.records.map((record) => record.traceId));
  return store.records
    .filter((record) => record.type === "span" && !record.parentId && visible.has(record.traceId))
    .sort((a, b) => b.timestamp - a.timestamp);
});
/** 追踪性能实际展示的 trace：优先当前选中，否则回退首条 */
const currentTraceId = computed(() => {
  const selected = performanceTraces.value.find((trace) => trace.traceId === activeTraceId.value);
  return (selected ?? performanceTraces.value[0])?.traceId;
});
const serviceModel = computed({
  get: () => store.service,
  set: (value: string) => store.setService(value),
});
const presetModel = computed<string | undefined>({
  get: () => store.preset || undefined,
  set: (value) => {
    if (typeof value === "string" && value) store.applyPreset(value);
  },
});
const presetOptions = TIME_PRESETS.map((item) => ({ value: item.key, label: item.label }));
const rangeModel = computed<[Dayjs, Dayjs]>(() => [dayjs(store.start), dayjs(store.end)]);
const serviceOptions = computed(() => store.services.map((value) => ({ value, label: value })));

/** 时间区间手动变化即视为自定义区间 */
function setRange(value: Dayjs[] | null) {
  const [from, to] = value ?? [];
  if (!from || !to) return;
  store.setRange(from.valueOf(), to.valueOf());
}
const typeOptions = [
  { value: "all", label: "全部类型" },
  { value: "span", label: "span" },
  { value: "event", label: "event" },
];

/** 输入防抖 300ms 后向数据层请求候选项，请求失败时静默保留上一次结果 */
function useSuggestions(
  field: "target" | "operation",
  suggest: (query: string) => Promise<string[]>,
) {
  const options = shallowRef<{ value: string; label: string }[]>([]);
  let timer: number | undefined;
  let sequence = 0;
  watch(
    [() => store.filters[field], () => store.service],
    () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(async () => {
        const request = ++sequence;
        try {
          const values = await suggest(store.filters[field]?.trim() ?? "");
          if (request === sequence)
            options.value = values.map((value) => ({ value, label: value }));
        } catch {
          // 候选项接口失败时静默处理
        }
      }, 300);
    },
    { immediate: true },
  );
  onScopeDispose(() => window.clearTimeout(timer));
  return options;
}
const targets = useSuggestions("target", (query) => store.searchTargets(query));
const operations = useSuggestions("operation", (query) => store.searchOperations(query));
const filterKey = computed(() => (store.hasFilters ? JSON.stringify(store.filters) : ""));

function showRecord(record: TelemetryRecord) {
  // 从树形结果中取根节点，保证图表拿到带 children 的完整调用树
  const root =
    store.records.find((entry) => entry.traceId === record.traceId && !entry.parentId) ?? record;
  selection.value = { record, root };
  if (root.type === "span") activeTraceId.value = root.traceId;
  detailOpen.value = true;
}

/** 点击行：只切换“追踪性能”当前选中的追踪，不打开详情 */
function focusRecord(record: TelemetryRecord) {
  const root =
    store.records.find((entry) => entry.traceId === record.traceId && !entry.parentId) ?? record;
  if (root.type === "span") activeTraceId.value = root.traceId;
}

const deleteOpen = shallowRef(false);
const deleteService = shallowRef(""); // 空字符串表示所有服务
const deleteMode = shallowRef("range");
const deleteRange = shallowRef<[Dayjs | null, Dayjs | null] | null>(null);
const deleteBefore = shallowRef<Dayjs | null>(null);
const deleting = shallowRef(false);
const deleteServiceOptions = computed(() => [
  { value: "", label: "所有服务" },
  ...store.services.map((value) => ({ value, label: value })),
]);
const deleteModes = [
  { value: "range", label: "按时间段" },
  { value: "before", label: "按时间点以前" },
];

function openDelete() {
  deleteService.value = store.service;
  deleteMode.value = "range";
  deleteRange.value = null;
  deleteBefore.value = null;
  deleteOpen.value = true;
}

function setDeleteRange(value: Dayjs[] | null) {
  deleteRange.value = value?.length ? [value[0] ?? null, value[1] ?? null] : null;
}

function setDeleteBefore(value: Dayjs | Dayjs[] | null) {
  deleteBefore.value = Array.isArray(value) ? (value[0] ?? null) : value;
}

async function confirmDelete() {
  const service = deleteService.value || null;
  let payload: Parameters<typeof store.removeData>[0];
  if (deleteMode.value === "before") {
    if (!deleteBefore.value) {
      message.warning("请选择时间点");
      return;
    }
    payload = { service, mode: "before", before: deleteBefore.value.valueOf() };
  } else {
    const [start, end] = deleteRange.value ?? [];
    if (!start || !end) {
      message.warning("请选择完整的时间段");
      return;
    }
    payload = { service, mode: "range", start: start.valueOf(), end: end.valueOf() };
  }
  deleting.value = true;
  try {
    const deleted = await store.removeData(payload);
    message.success(`已删除 ${deleted} 条数据`);
    deleteOpen.value = false;
  } catch {
    message.error("删除失败");
  } finally {
    deleting.value = false;
  }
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
          ><Clock3 :size="16" /><span class="sr-only">时间预设</span>
          <Select
            id="range"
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
            id="time-range"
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
          <Radio :size="16" /><label for="live-switch">自动刷新</label
          ><Switch
            id="live-switch"
            v-model:checked="store.live"
            size="small"
            aria-label="自动刷新"
          />
        </div>
        <Button class="delete-trigger" danger @click="openDelete">
          <template #icon><Trash2 :size="14" /></template>删除数据
        </Button>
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
          v-model:value="store.filters.target"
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
          v-model:value="store.filters.operation"
          :options="operations"
          :show-search="{ filterOption: false }"
          placeholder="模糊匹配 operation_name"
          allow-clear
        />
      </div>
      <div class="filter-field">
        <label for="type">类型</label>
        <Select
          id="type"
          v-model:value="store.filters.type"
          :options="typeOptions"
          :virtual="false"
        />
      </div>
      <Button class="reset" :disabled="!store.hasFilters" @click="store.clearFilters">
        <template #icon><RotateCcw :size="14" /></template>重置筛选
      </Button>
    </section>
    <div class="workspace-grid">
      <AttributeFilters :key="store.service" />
      <div class="content">
        <TelemetryOverview :start="store.start" :end="store.end" :summary="store.summary" />
        <TracePerformance
          :traces="performanceTraces"
          :active-id="activeTraceId"
          @select="activeTraceId = $event"
        />
        <TelemetryTable
          :records="store.records"
          :matched="store.matched"
          :filter-key="filterKey"
          :active-trace-id="currentTraceId"
          @select="showRecord"
          @focus="focusRecord"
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
    <Modal v-model:open="deleteOpen" title="删除数据" :footer="null">
      <div class="delete-form">
        <div class="delete-field">
          <label for="delete-service"><Server :size="14" />服务</label>
          <Select
            id="delete-service"
            v-model:value="deleteService"
            :options="deleteServiceOptions"
            :virtual="false"
            :allow-clear="false"
          />
        </div>
        <div class="delete-field">
          <label for="delete-mode">时间条件</label>
          <Segmented id="delete-mode" v-model:value="deleteMode" :options="deleteModes" block />
        </div>
        <div v-if="deleteMode === 'range'" class="delete-field">
          <label for="delete-range">时间段</label>
          <DateRangePicker
            id="delete-range"
            :value="deleteRange"
            show-time
            format="YYYY-MM-DD HH:mm:ss"
            @update:value="setDeleteRange"
          />
        </div>
        <div v-else class="delete-field">
          <label for="delete-before">时间点以前</label>
          <DatePicker
            id="delete-before"
            :value="deleteBefore"
            show-time
            format="YYYY-MM-DD HH:mm:ss"
            @update:value="setDeleteBefore"
          />
        </div>
      </div>
      <div class="delete-actions">
        <Button @click="deleteOpen = false">取消</Button>
        <Popconfirm
          title="删除后不可恢复，确认删除？"
          ok-text="删除"
          cancel-text="取消"
          :ok-button-props="{ danger: true }"
          @confirm="confirmDelete"
        >
          <Button danger :loading="deleting">确认删除</Button>
        </Popconfirm>
      </div>
    </Modal>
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
.delete-trigger {
  min-height: 34px;
}
.delete-form {
  display: grid;
  gap: 13px;
  padding: 4px 0;
}
.delete-field {
  display: grid;
  gap: 6px;
}
.delete-field label {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  font-weight: 600;
  color: #526b84;
}
.delete-actions {
  display: flex;
  justify-content: flex-end;
  gap: 9px;
  margin-top: 20px;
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
  .time-range,
  .time-range :deep(.ant-picker) {
    width: 100%;
  }
  .workspace-grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .content {
    grid-row: 1;
  }
}
</style>
