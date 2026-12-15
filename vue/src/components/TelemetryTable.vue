<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, shallowRef, useTemplateRef, watch } from "vue";
import { Button, Popover, Tooltip, message } from "antdv-next";
import { ResizeObserver } from "@juggle/resize-observer";
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronRight,
  ChevronsUpDown,
  Columns3,
  Copy,
  ExternalLink,
  ListTree,
  SearchX,
} from "@lucide/vue";
import { flattenRecords, formatTime } from "@/telemetry/format";
import type { TelemetryRecord } from "@/stores/telemetry";

const { records, matched, filterKey, activeTraceId } = defineProps<{
  records: readonly TelemetryRecord[];
  matched: ReadonlySet<string>;
  filterKey: string;
  /** 当前追踪性能选中的 trace，用于高亮对应行 */
  activeTraceId?: string;
}>();
const emit = defineEmits<{
  select: [record: TelemetryRecord];
  focus: [record: TelemetryRecord];
}>();

interface Column {
  key: string;
  label: string;
  /** 初始可见 */
  initial?: boolean;
  /** 属性列对应的属性名 */
  attribute?: string;
  /** 默认宽度 */
  width: number;
  /** 最小宽度 */
  minWidth: number;
}

const ROW_HEIGHT = 38;
/** 可视区上下额外渲染的行数 */
const OVERSCAN = 6;

const STORAGE_KEY = "otel.telemetry-table.columns.v1";
/** 树形展开列：基础左内边距、每层缩进、箭头尺寸、右侧留白 */
const TREE_BASE_PADDING = 14;
const TREE_INDENT = 12;
const ARROW_SIZE = 22;
const TREE_RIGHT_GAP = 10;

const fixedColumns: Column[] = [
  { key: "timestamp", label: "时间戳", initial: true, width: 140, minWidth: 140 },
  { key: "type", label: "类型", initial: true, width: 86, minWidth: 70 },
  { key: "target", label: "模块", initial: true, width: 235, minWidth: 120 },
  { key: "operation", label: "操作名", initial: true, width: 210, minWidth: 110 },
  { key: "duration", label: "耗时", initial: true, width: 96, minWidth: 76 },
  { key: "traceId", label: "Trace ID", width: 190, minWidth: 100 },
  { key: "id", label: "记录 ID", width: 120, minWidth: 80 },
  { key: "parentId", label: "父 Span ID", width: 150, minWidth: 100 },
];

/** 当前记录中出现过的属性名，每个属性单独成列 */
const attributeColumns = computed<Column[]>(() => {
  const names = new Set<string>();
  for (const record of flattenRecords(records)) {
    for (const name of Object.keys(record.attributes ?? {})) names.add(name);
  }
  return [...names]
    .sort((a, b) => a.localeCompare(b))
    .map((name) => ({
      key: `attr:${name}`,
      label: name,
      attribute: name,
      width: 170,
      minWidth: 90,
    }));
});

const allColumns = computed(() => [...fixedColumns, ...attributeColumns.value]);

interface StoredColumns {
  order: string[];
  widths: Record<string, number>;
  visible: string[];
}

function readStoredColumns(): Partial<StoredColumns> {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as Partial<StoredColumns>) : {};
  } catch {
    return {};
  }
}

const stored = readStoredColumns();
const columnOrder = shallowRef<string[]>(
  Array.isArray(stored.order) ? stored.order.filter((key) => typeof key === "string") : [],
);
const columnWidths = reactive<Record<string, number>>(
  stored.widths && typeof stored.widths === "object" ? { ...stored.widths } : {},
);
const visibleKeys = shallowRef<string[]>(
  Array.isArray(stored.visible) && stored.visible.length
    ? stored.visible.filter((key) => typeof key === "string")
    : fixedColumns.filter((column) => column.initial).map((column) => column.key),
);

/** 按缓存顺序排列列，新出现的列追加在末尾 */
const orderedColumns = computed<Column[]>(() => {
  const byKey = new Map(allColumns.value.map((column) => [column.key, column]));
  const ordered: Column[] = [];
  for (const key of columnOrder.value) {
    const column = byKey.get(key);
    if (column && !ordered.includes(column)) ordered.push(column);
  }
  for (const column of allColumns.value) {
    if (!ordered.includes(column)) ordered.push(column);
  }
  return ordered;
});
const visibleColumns = computed<Column[]>(() => {
  const visible = orderedColumns.value.filter((column) => visibleKeys.value.includes(column.key));
  return visible.length ? visible : orderedColumns.value.slice(0, 1);
});

function widthOf(column: Column) {
  const storedWidth = columnWidths[column.key];
  return Math.max(
    column.minWidth,
    typeof storedWidth === "number" && Number.isFinite(storedWidth) ? storedWidth : column.width,
  );
}

/** 数据中最深的层级，用于给展开箭头留出足够宽度 */
const maxDepth = computed(() => {
  let depth = 0;
  const visit = (nodes: readonly TelemetryRecord[], level: number) => {
    for (const node of nodes) {
      depth = Math.max(depth, level);
      if (node.children?.length) visit(node.children, level + 1);
    }
  };
  visit(records, 0);
  return depth;
});
const treeColumnWidth = computed(
  () => TREE_BASE_PADDING + maxDepth.value * TREE_INDENT + ARROW_SIZE + TREE_RIGHT_GAP,
);

const gridTemplate = computed(
  () =>
    `${treeColumnWidth.value}px ${visibleColumns.value.map((column) => `${widthOf(column)}px`).join(" ")}`,
);
const totalWidth = computed(
  () =>
    treeColumnWidth.value + visibleColumns.value.reduce((sum, column) => sum + widthOf(column), 0),
);

let persistTimer: number | undefined;

function persistColumns() {
  window.clearTimeout(persistTimer);
  // 拖拽列宽会连续触发，合并写入
  persistTimer = window.setTimeout(() => {
    try {
      window.localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          order: columnOrder.value,
          visible: visibleKeys.value,
          widths: { ...columnWidths },
        }),
      );
    } catch {
      // 存储不可用时退化为会话内配置
    }
  }, 120);
}
watch([columnOrder, visibleKeys, columnWidths], persistColumns, { deep: true });

/* 列宽拖拽 */
let resizing: { key: string; startX: number; startWidth: number; minWidth: number } | undefined;

function startResize(event: PointerEvent, column: Column) {
  event.preventDefault();
  event.stopPropagation();
  resizing = {
    key: column.key,
    startX: event.clientX,
    startWidth: widthOf(column),
    minWidth: column.minWidth,
  };
  window.addEventListener("pointermove", onResize);
  window.addEventListener("pointerup", stopResize);
}

function onResize(event: PointerEvent) {
  if (!resizing) return;
  columnWidths[resizing.key] = Math.max(
    resizing.minWidth,
    Math.round(resizing.startWidth + event.clientX - resizing.startX),
  );
}

function stopResize() {
  resizing = undefined;
  window.removeEventListener("pointermove", onResize);
  window.removeEventListener("pointerup", stopResize);
}

/* 列顺序拖拽 */
const draggingKey = shallowRef<string>();

function startDrag(event: DragEvent, column: Column) {
  draggingKey.value = column.key;
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", column.key);
  }
}

function dropColumn(event: DragEvent, column: Column) {
  event.preventDefault();
  const source = draggingKey.value ?? event.dataTransfer?.getData("text/plain");
  draggingKey.value = undefined;
  if (!source || source === column.key) return;
  const order = orderedColumns.value.map((entry) => entry.key);
  const from = order.indexOf(source);
  const to = order.indexOf(column.key);
  if (from < 0 || to < 0) return;
  order.splice(from, 1);
  order.splice(to, 0, source);
  columnOrder.value = order;
}

/* 展开状态 */
const expanded = shallowRef(new Set<string>());
const expandable = computed(() =>
  flattenRecords(records)
    .filter((record) => record.children?.length)
    .map((record) => record.id),
);
const allExpanded = computed(
  () => expandable.value.length > 0 && expandable.value.every((id) => expanded.value.has(id)),
);

function toggleRow(id: string) {
  const next = new Set(expanded.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  expanded.value = next;
}

function toggleAll() {
  expanded.value = allExpanded.value ? new Set() : new Set(expandable.value);
}

/* 排序：仅在同层内重排，保持调用树结构 */
type SortDirection = "asc" | "desc";
const sortKey = shallowRef("timestamp");
const sortDirection = shallowRef<SortDirection>("desc");

function sortValue(record: TelemetryRecord, key: string): string | number | undefined {
  if (key.startsWith("attr:")) return record.attributes?.[key.slice(5)] ?? "";
  switch (key) {
    case "timestamp":
      return record.timestamp;
    case "duration":
      return record.duration;
    default:
      return String((record as unknown as Record<string, unknown>)[key] ?? "");
  }
}

function compareValues(a: string | number, b: string | number, numeric: boolean) {
  if (numeric) return Number(a) - Number(b);
  return String(a).localeCompare(String(b), "zh-CN", { numeric: true });
}

const sortedRecords = computed(() => {
  const key = sortKey.value;
  const direction = sortDirection.value === "asc" ? 1 : -1;
  const numeric = key === "timestamp" || key === "duration";
  const sortLevel = (nodes: readonly TelemetryRecord[]): TelemetryRecord[] =>
    [...nodes]
      .sort((a, b) => {
        const left = sortValue(a, key);
        const right = sortValue(b, key);
        const leftEmpty = left === undefined || left === "";
        const rightEmpty = right === undefined || right === "";
        // 空值无论升降序都排在最后
        if (leftEmpty || rightEmpty) return leftEmpty === rightEmpty ? 0 : leftEmpty ? 1 : -1;
        return compareValues(left, right, numeric) * direction;
      })
      .map((node) =>
        node.children?.length ? { ...node, children: sortLevel(node.children) } : node,
      );
  return sortLevel(records);
});

const sortLabel = computed(
  () => allColumns.value.find((column) => column.key === sortKey.value)?.label ?? sortKey.value,
);

function toggleSort(column: Column) {
  if (sortKey.value === column.key) {
    sortDirection.value = sortDirection.value === "asc" ? "desc" : "asc";
  } else {
    sortKey.value = column.key;
    sortDirection.value = "asc";
  }
}

/* 行摊平 + 虚拟滚动 */
interface Row {
  record: TelemetryRecord;
  depth: number;
}

const rows = computed<Row[]>(() => {
  const list: Row[] = [];
  const visit = (nodes: readonly TelemetryRecord[], depth: number) => {
    for (const record of nodes) {
      list.push({ record, depth });
      if (record.children && expanded.value.has(record.id)) visit(record.children, depth + 1);
    }
  };
  visit(sortedRecords.value, 0);
  return list;
});

const viewport = useTemplateRef<HTMLElement>("viewport");
const tableHead = useTemplateRef<HTMLElement>("table-head");
const scrollTop = shallowRef(0);
const viewportHeight = shallowRef(0);

watch(
  [viewport, tableHead],
  ([element, head], _, onCleanup) => {
    if (!element || !head) {
      scrollTop.value = 0;
      viewportHeight.value = 0;
      return;
    }
    const measure = () => {
      viewportHeight.value = Math.max(0, element.clientHeight - head.offsetHeight);
      scrollTop.value = element.scrollTop;
    };
    const observer = new (window.ResizeObserver ?? ResizeObserver)(measure);
    observer.observe(element);
    observer.observe(head);
    measure();
    onCleanup(() => observer.disconnect());
  },
  { flush: "post" },
);

const windowRows = computed(() => {
  const start = Math.max(0, Math.floor(scrollTop.value / ROW_HEIGHT) - OVERSCAN);
  const end = Math.min(
    rows.value.length,
    Math.ceil((scrollTop.value + viewportHeight.value) / ROW_HEIGHT) + OVERSCAN,
  );
  return rows.value.slice(start, end).map((row, index) => ({ ...row, index: start + index }));
});

function onScroll(event: Event) {
  scrollTop.value = (event.target as HTMLElement).scrollTop;
}

watch(
  () => filterKey,
  (key) => {
    expanded.value = key ? new Set(expandable.value) : new Set();
    scrollTop.value = 0;
    if (viewport.value) viewport.value.scrollTop = 0;
  },
);

onBeforeUnmount(() => {
  window.clearTimeout(persistTimer);
  window.clearTimeout(copiedTimer);
  stopResize();
});

function field(record: TelemetryRecord, column: Column) {
  if (column.attribute !== undefined) {
    return record.attributes?.[column.attribute] ?? "—";
  }
  switch (column.key) {
    case "timestamp":
      return formatTime(record.timestamp);
    case "duration":
      return record.duration === undefined ? "—" : `${record.duration} ms`;
    default:
      return String((record as unknown as Record<string, unknown>)[column.key] ?? "—");
  }
}

/* 全部复制为 Markdown 表格 */
const copied = shallowRef(false);
let copiedTimer: number | undefined;

function markdownCell(value: string) {
  return value.trim().replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>");
}

function buildMarkdown() {
  const columns = visibleColumns.value;
  const header = `| ${columns.map((column) => markdownCell(column.label)).join(" | ")} |`;
  const divider = `| ${columns.map(() => "---").join(" | ")} |`;
  const body = rows.value.map(
    (row) => `| ${columns.map((column) => markdownCell(field(row.record, column))).join(" | ")} |`,
  );
  return [header, divider, ...body].join("\n");
}

async function writeClipboard(text: string) {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // 非安全上下文或权限被拒时退回 execCommand
    }
  }
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.append(textarea);
  textarea.select();
  const ok = document.execCommand("copy");
  textarea.remove();
  if (!ok) throw new Error("clipboard unavailable");
}

async function copyAll() {
  try {
    await writeClipboard(buildMarkdown());
    copied.value = true;
    window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    message.error("复制失败，请检查剪贴板权限");
  }
}
</script>

<template>
  <section class="surface records" aria-labelledby="records-title">
    <div class="records-header">
      <div class="records-title">
        <h2 id="records-title">追踪记录</h2>
        <span class="record-count mono" title="匹配记录数">{{ matched.size }} 条</span>
      </div>
      <div class="table-actions">
        <Button
          size="small"
          :disabled="!rows.length"
          title="将当前全部行复制为 Markdown 表格"
          @click="copyAll"
        >
          <template #icon>
            <Check v-if="copied" :size="14" />
            <Copy v-else :size="14" />
          </template>
          {{ copied ? "已复制" : "全部复制" }}
        </Button>
        <Button size="small" :disabled="!expandable.length" @click="toggleAll">
          <template #icon><ListTree :size="14" /></template
          >{{ allExpanded ? "全部收起" : "全部展开" }}
        </Button>
        <Popover trigger="click" placement="bottomRight">
          <template #content>
            <div class="column-options" role="group" aria-label="显示列">
              <label
                v-for="column in orderedColumns"
                :key="column.key"
                :class="{ 'column-attribute-label': column.attribute !== undefined }"
              >
                <input
                  v-model="visibleKeys"
                  type="checkbox"
                  :value="column.key"
                  :disabled="visibleColumns.length === 1 && visibleKeys.includes(column.key)"
                />
                <span class="column-label" :title="column.label">{{ column.label }}</span>
              </label>
            </div>
          </template>
          <Button size="small">
            <template #icon><Columns3 :size="14" /></template>显示列
          </Button>
        </Popover>
      </div>
    </div>
    <div v-if="!rows.length" class="empty-table">
      <SearchX :size="27" /><strong>没有匹配的记录</strong><span>调整筛选条件或扩大时间范围。</span>
    </div>
    <div
      v-else
      ref="viewport"
      class="table-viewport"
      tabindex="0"
      role="table"
      aria-label="追踪记录表格"
      @scroll.passive="onScroll"
    >
      <div class="table-content" :style="{ minWidth: `${totalWidth}px` }">
        <div
          ref="table-head"
          class="table-head"
          role="row"
          :style="{ gridTemplateColumns: gridTemplate }"
        >
          <div class="tree-cell" role="columnheader"><span class="sr-only">展开 Span</span></div>
          <div
            v-for="column in visibleColumns"
            :key="column.key"
            class="head-cell"
            :class="{ dragging: draggingKey === column.key }"
            role="columnheader"
            draggable="true"
            :aria-sort="
              sortKey === column.key
                ? sortDirection === 'asc'
                  ? 'ascending'
                  : 'descending'
                : 'none'
            "
            @dragstart="startDrag($event, column)"
            @dragover.prevent
            @drop="dropColumn($event, column)"
            @dragend="draggingKey = undefined"
          >
            <button type="button" class="sort" @click="toggleSort(column)">
              <span class="head-label">{{ column.label }}</span>
              <ArrowUp v-if="sortKey === column.key && sortDirection === 'asc'" :size="13" />
              <ArrowDown v-else-if="sortKey === column.key" :size="13" />
              <ChevronsUpDown v-else :size="13" class="sort-idle" />
            </button>
            <span
              class="resizer"
              role="separator"
              aria-orientation="vertical"
              @pointerdown="startResize($event, column)"
              @click.stop
            />
          </div>
        </div>
        <div
          class="table-body"
          role="rowgroup"
          :style="{ height: `${rows.length * ROW_HEIGHT}px` }"
        >
          <div
            v-for="row in windowRows"
            :key="row.record.id"
            class="table-row"
            :class="{
              child: row.depth > 0,
              context: !matched.has(row.record.id),
              active: activeTraceId !== undefined && row.record.traceId === activeTraceId,
            }"
            role="row"
            :style="{ top: `${row.index * ROW_HEIGHT}px`, gridTemplateColumns: gridTemplate }"
            @click="emit('focus', row.record)"
          >
            <div
              class="tree-cell"
              role="cell"
              :style="{
                paddingLeft: `${TREE_BASE_PADDING + Math.min(row.depth, maxDepth) * TREE_INDENT}px`,
              }"
            >
              <button
                v-if="row.record.children?.length"
                type="button"
                class="branch"
                :aria-expanded="expanded.has(row.record.id)"
                :aria-label="`${expanded.has(row.record.id) ? '收起' : '展开'} ${row.record.operation}`"
                @click="toggleRow(row.record.id)"
              >
                <ChevronRight :size="15" :class="{ expanded: expanded.has(row.record.id) }" />
              </button>
              <span v-else class="leaf" :class="{ nested: row.depth > 0 }" />
            </div>
            <div
              v-for="column in visibleColumns"
              :key="column.key"
              class="cell"
              :class="[
                column.attribute === undefined ? `column-${column.key}` : 'column-attribute',
                { mono: column.key !== 'type' },
              ]"
              role="cell"
            >
              <span v-if="column.key === 'type'" class="kind" :class="row.record.type">{{
                row.record.type
              }}</span>
              <div v-else-if="column.key === 'target'" class="target-cell">
                <Tooltip title="打开追踪详情">
                  <button
                    type="button"
                    class="icon-button detail-trigger"
                    :aria-label="`查看 ${row.record.operation} 详情`"
                    @click.stop="emit('select', row.record)"
                  >
                    <ExternalLink :size="14" />
                  </button>
                </Tooltip>
                <span class="value" :title="row.record.target">{{ row.record.target }}</span>
              </div>
              <span v-else class="value" :title="field(row.record, column)">{{
                field(row.record, column)
              }}</span>
            </div>
          </div>
        </div>
      </div>
    </div>
    <div v-if="rows.length" class="table-footer">
      <span
        ><ChevronsUpDown :size="13" />{{ sortLabel }} ·
        {{ sortDirection === "asc" ? "正序" : "倒序" }}</span
      >
      <span>共 {{ rows.length }} 行</span>
    </div>
  </section>
</template>

<style scoped>
.records {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  min-height: 0;
  overflow: clip;
}
.records-header,
.records-title,
.table-actions {
  display: flex;
  align-items: center;
  gap: 9px;
}
.records-header {
  justify-content: space-between;
  padding: 5px 12px;
  min-height: 36px;
  flex-wrap: wrap;
}
h2 {
  margin: 0;
  font-size: 16px;
}
.record-count {
  color: #526b83;
  background: #edf3f9;
  border-radius: 5px;
  padding: 3px 7px;
  font-size: 11px;
}
.column-options {
  display: grid;
  min-width: 165px;
  max-height: min(320px, 40dvh);
  overflow: auto;
  overscroll-behavior: contain;
}
.column-options label {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 28px;
  white-space: nowrap;
  cursor: pointer;
}
.column-options input {
  accent-color: var(--primary);
}
.column-label {
  max-width: 175px;
  overflow: hidden;
  text-overflow: ellipsis;
}
.column-attribute-label .column-label {
  font-family: var(--mono);
  font-size: 11.5px;
}
.table-viewport {
  overflow: auto;
  overscroll-behavior: contain;
  border-top: 1px solid #e5ecf3;
  border-bottom: 1px solid #e5ecf3;
}
.table-content {
  position: relative;
  width: 100%;
}
.table-head {
  position: sticky;
  top: 0;
  z-index: 2;
  display: grid;
  align-items: stretch;
  height: 35px;
  background: #f3f7fb;
  color: #516a82;
  font-size: 12px;
  font-weight: 600;
  border-bottom: 1px solid #e6edf4;
}
.head-cell {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
  padding: 0 11px;
  border-right: 1px solid #e6edf4;
  background: inherit;
  cursor: grab;
}
.head-cell.dragging {
  opacity: 0.55;
}
.sort {
  display: flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
}
.sort:hover {
  color: var(--primary);
}
.head-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sort-idle {
  opacity: 0.35;
}
.resizer {
  position: absolute;
  top: 0;
  right: -3px;
  bottom: 0;
  width: 7px;
  z-index: 1;
  cursor: col-resize;
  touch-action: none;
}
.resizer:hover {
  background: #cfe0f2;
}
.table-body {
  position: relative;
}
.table-row {
  position: absolute;
  left: 0;
  right: 0;
  display: grid;
  align-items: center;
  height: 38px;
  width: 100%;
  border-bottom: 1px solid #edf2f6;
  color: #304863;
  font-size: 12px;
  white-space: nowrap;
}
.table-row.child {
  background: #f8fbfe;
}
.table-row:hover {
  background: #edf5ff;
}
.table-row.active {
  background: #e6f0fe;
  box-shadow: inset 3px 0 0 var(--primary);
}
.table-row.context {
  color: #677d93;
}
.tree-cell {
  display: flex;
  align-items: center;
  min-width: 0;
  padding: 0 1px 0 12px;
}
.branch,
.leaf {
  display: inline-grid;
  width: 22px;
  height: 22px;
  place-items: center;
  vertical-align: middle;
}
.branch {
  border: 0;
  background: transparent;
  border-radius: 4px;
  color: #537395;
}
.branch:hover {
  color: var(--primary);
  background: #e1edfc;
}
.expanded {
  transform: rotate(90deg);
}
.leaf.nested::before {
  content: "";
  width: 7px;
  height: 7px;
  border-left: 1px solid #9fb6cd;
  border-bottom: 1px solid #9fb6cd;
}
.cell {
  display: flex;
  align-items: center;
  min-width: 0;
  padding: 0 11px;
  overflow: hidden;
}
.value {
  display: block;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.column-duration {
  color: #284e86;
}
.target-cell {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.detail-trigger {
  flex: none;
  width: 22px;
  height: 22px;
  color: #537395;
}
.table-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  padding: 4px 12px;
  color: var(--muted);
  font-size: 11px;
}
.table-footer span:first-child {
  display: flex;
  align-items: center;
  gap: 4px;
}
.empty-table {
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
</style>
