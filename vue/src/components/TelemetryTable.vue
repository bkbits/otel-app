<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { Button } from "antdv-next";
import {
  ArrowDown,
  ArrowUp,
  ChevronRight,
  ChevronsUpDown,
  Columns3,
  ExternalLink,
  ListTree,
  SearchX,
} from "@lucide/vue";
import { flattenRecords, formatTime } from "@/telemetry/format";
import type { TelemetryRecord } from "@/stores/telemetry";

const { records, matched, ascending, filterKey } = defineProps<{
  records: readonly TelemetryRecord[];
  matched: ReadonlySet<string>;
  ascending: boolean;
  filterKey: string;
}>();
const emit = defineEmits<{ sort: []; select: [record: TelemetryRecord] }>();

interface Column {
  key: string;
  label: string;
  /** 初始可见 */
  initial?: boolean;
  /** 属性列对应的属性名 */
  attribute?: string;
}

const fixedColumns: Column[] = [
  { key: "timestamp", label: "时间戳", initial: true },
  { key: "type", label: "类型", initial: true },
  { key: "target", label: "模块", initial: true },
  { key: "operation", label: "操作名", initial: true },
  { key: "duration", label: "耗时", initial: true },
  { key: "traceId", label: "Trace ID" },
  { key: "id", label: "记录 ID" },
  { key: "parentId", label: "父 Span ID" },
];

/** 当前记录中出现过的属性名，每个属性单独成列 */
const attributeColumns = computed<Column[]>(() => {
  const names = new Set<string>();
  for (const record of flattenRecords(records)) {
    for (const name of Object.keys(record.attributes ?? {})) names.add(name);
  }
  return [...names]
    .sort((a, b) => a.localeCompare(b))
    .map((name) => ({ key: `attr:${name}`, label: name, attribute: name }));
});
const visibleKeys = shallowRef<string[]>(
  fixedColumns.filter((column) => column.initial).map((column) => column.key),
);
const visibleColumns = computed(() =>
  [...fixedColumns, ...attributeColumns.value].filter((column) =>
    visibleKeys.value.includes(column.key),
  ),
);
const expanded = shallowRef(new Set<string>());
const expandable = computed(() =>
  flattenRecords(records)
    .filter((record) => record.children?.length)
    .map((record) => record.id),
);
const allExpanded = computed(
  () => expandable.value.length > 0 && expandable.value.every((id) => expanded.value.has(id)),
);

watch(
  () => filterKey,
  (key) => {
    expanded.value = key ? new Set(expandable.value) : new Set();
  },
);

const visibleRows = computed(() => {
  const rows: { record: TelemetryRecord; depth: number }[] = [];
  function visit(nodes: readonly TelemetryRecord[], depth: number) {
    for (const record of nodes) {
      rows.push({ record, depth });
      if (record.children && expanded.value.has(record.id)) visit(record.children, depth + 1);
    }
  }
  visit(records, 0);
  return rows;
});

function toggleRow(id: string) {
  const next = new Set(expanded.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  expanded.value = next;
}

function toggleAll() {
  expanded.value = allExpanded.value ? new Set() : new Set(expandable.value);
}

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
</script>

<template>
  <section class="surface records" aria-labelledby="records-title">
    <div class="records-header">
      <div class="records-title">
        <h2 id="records-title">追踪记录</h2>
        <span class="record-count mono" title="匹配记录数">{{ matched.size }} 条</span>
      </div>
      <div class="table-actions">
        <Button size="small" :disabled="!expandable.length" @click="toggleAll">
          <template #icon><ListTree :size="14" /></template
          >{{ allExpanded ? "全部收起" : "全部展开" }}
        </Button>
        <details class="column-menu">
          <summary><Columns3 :size="14" />显示列</summary>
          <div class="column-options" role="group" aria-label="显示列">
            <label v-for="column in fixedColumns" :key="column.key">
              <input
                v-model="visibleKeys"
                type="checkbox"
                :value="column.key"
                :disabled="visibleColumns.length === 1 && visibleKeys.includes(column.key)"
              />
              {{ column.label }}
            </label>
            <template v-if="attributeColumns.length">
              <span class="column-group">属性</span>
              <label v-for="column in attributeColumns" :key="column.key">
                <input
                  v-model="visibleKeys"
                  type="checkbox"
                  :value="column.key"
                  :disabled="visibleColumns.length === 1 && visibleKeys.includes(column.key)"
                />
                <span class="column-attribute-label" :title="column.label">{{ column.label }}</span>
              </label>
            </template>
          </div>
        </details>
      </div>
    </div>
    <div v-if="!visibleRows.length" class="empty-table">
      <SearchX :size="27" /><strong>没有匹配的记录</strong><span>调整筛选条件或扩大时间范围。</span>
    </div>
    <div v-else class="table-scroll" tabindex="0" aria-label="追踪记录表格">
      <table>
        <thead>
          <tr>
            <th class="tree-cell" scope="col"><span class="sr-only">展开 Span</span></th>
            <th
              v-for="column in visibleColumns"
              :key="column.key"
              scope="col"
              :aria-sort="
                column.key === 'timestamp' ? (ascending ? 'ascending' : 'descending') : undefined
              "
            >
              <button
                v-if="column.key === 'timestamp'"
                type="button"
                class="sort"
                @click="emit('sort')"
              >
                {{ column.label }} <ArrowUp v-if="ascending" :size="13" /><ArrowDown
                  v-else
                  :size="13"
                />
              </button>
              <template v-else>{{ column.label }}</template>
            </th>
            <th scope="col" class="details-heading"><span class="sr-only">详情</span></th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="{ record, depth } in visibleRows"
            :key="record.id"
            :class="{ child: depth > 0, context: !matched.has(record.id) }"
          >
            <td class="tree-cell" :style="{ paddingLeft: `${12 + depth * 11}px` }">
              <button
                v-if="record.children?.length"
                type="button"
                class="branch"
                :aria-expanded="expanded.has(record.id)"
                :aria-label="`${expanded.has(record.id) ? '收起' : '展开'} ${record.operation}`"
                @click="toggleRow(record.id)"
              >
                <ChevronRight :size="15" :class="{ expanded: expanded.has(record.id) }" />
              </button>
              <span v-else class="leaf" :class="{ nested: depth > 0 }" />
            </td>
            <td
              v-for="column in visibleColumns"
              :key="column.key"
              :class="[
                column.attribute === undefined ? `column-${column.key}` : 'column-attribute',
                { mono: column.key !== 'type' },
              ]"
            >
              <span v-if="column.key === 'type'" class="kind" :class="record.type">{{
                record.type
              }}</span>
              <button
                v-else-if="column.key === 'operation'"
                class="operation"
                type="button"
                :title="record.operation"
                @click="emit('select', record)"
              >
                {{ record.operation }}
              </button>
              <span v-else class="value" :title="field(record, column)">{{
                field(record, column)
              }}</span>
            </td>
            <td class="details-cell">
              <button
                type="button"
                class="icon-button"
                :aria-label="`查看 ${record.operation} 详情`"
                @click="emit('select', record)"
              >
                <ExternalLink :size="14" />
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="visibleRows.length" class="table-footer">
      <span><ChevronsUpDown :size="13" />{{ ascending ? "时间正序" : "时间倒序" }}</span>
      <span>显示 {{ visibleRows.length }} 行</span>
    </div>
  </section>
</template>

<style scoped>
.records-header,
.records-title,
.table-actions {
  display: flex;
  align-items: center;
  gap: 9px;
}
.records-header {
  justify-content: space-between;
  padding: 13px 16px;
  min-height: 58px;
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
.column-menu {
  position: relative;
  font-size: 13px;
}
.column-menu summary {
  display: flex;
  align-items: center;
  list-style: none;
  gap: 6px;
  min-height: 25px;
  border: 1px solid #d9d9d9;
  border-radius: 5px;
  padding: 1px 8px;
  cursor: pointer;
}
.column-menu summary::-webkit-details-marker {
  display: none;
}
.column-menu summary:hover {
  color: var(--primary);
  border-color: var(--primary);
}
.column-options {
  position: absolute;
  z-index: 5;
  top: calc(100% + 6px);
  right: 0;
  display: grid;
  min-width: 155px;
  max-height: 320px;
  overflow: auto;
  padding: 8px 10px;
  background: white;
  border: 1px solid var(--line);
  border-radius: 8px;
  box-shadow: 0 8px 20px #192b4226;
}
.column-group {
  margin: 5px 0 1px;
  padding-top: 5px;
  border-top: 1px solid #e6edf4;
  color: var(--muted);
  font-size: 11px;
}
.column-attribute-label {
  max-width: 175px;
  overflow: hidden;
  text-overflow: ellipsis;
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
.table-scroll {
  max-height: 460px;
  overflow: auto;
  border-top: 1px solid #e5ecf3;
  border-bottom: 1px solid #e5ecf3;
}
table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  text-align: left;
  font-size: 12px;
  white-space: nowrap;
}
th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: #f3f7fb;
  color: #516a82;
  font-weight: 600;
  height: 35px;
  border-bottom: 1px solid #e6edf4;
}
th,
td {
  padding: 0 11px;
}
td {
  height: 38px;
  border-bottom: 1px solid #edf2f6;
  color: #304863;
}
tr:last-child td {
  border-bottom: 0;
}
tbody tr.child {
  background: #f8fbfe;
}
tbody tr:hover {
  background: #edf5ff;
}
.context td {
  color: #677d93;
}
.tree-cell {
  width: 38px;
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
.sort,
.operation {
  padding: 0;
  border: 0;
  background: transparent;
}
.sort {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--primary);
}
.operation {
  color: #1b4f91;
  font-family: inherit;
  font-weight: 600;
}
.operation:hover {
  text-decoration: underline;
}
.value,
.operation {
  display: inline-block;
  max-width: 225px;
  overflow: hidden;
  text-overflow: ellipsis;
  vertical-align: middle;
}
.column-duration {
  color: #284e86;
}
.details-cell,
.details-heading {
  width: 43px;
  padding: 0 6px 0 0;
  text-align: center;
}
.table-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  padding: 10px 15px;
  color: var(--muted);
  font-size: 11px;
}
.table-footer span:first-child {
  display: flex;
  align-items: center;
  gap: 4px;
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
</style>
