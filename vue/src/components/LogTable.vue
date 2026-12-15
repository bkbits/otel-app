<script setup lang="ts">
import { computed, shallowRef, useTemplateRef, watch } from "vue";
import { ResizeObserver } from "@juggle/resize-observer";
import { formatDateTime, formatTime } from "@/telemetry/format";
import type { LogDto } from "@/api/types";

const { logs } = defineProps<{ logs: readonly LogDto[] }>();
const emit = defineEmits<{ select: [log: LogDto] }>();

const ROW_HEIGHT = 36;
const HEAD_HEIGHT = 36;
/** 可视区上下额外渲染的行数 */
const OVERSCAN = 8;

const viewport = useTemplateRef<HTMLElement>("viewport");
const scrollTop = shallowRef(0);
const viewportHeight = shallowRef(0);

watch(
  viewport,
  (element, _, onCleanup) => {
    if (!element) {
      viewportHeight.value = 0;
      return;
    }
    const measure = () => {
      viewportHeight.value = element.clientHeight;
    };
    const observer = new (window.ResizeObserver ?? ResizeObserver)(measure);
    observer.observe(element);
    measure();
    onCleanup(() => observer.disconnect());
  },
  { flush: "post" },
);

const visibleRows = computed(() => {
  const bodyHeight = Math.max(0, viewportHeight.value - HEAD_HEIGHT);
  const offset = Math.max(0, scrollTop.value - HEAD_HEIGHT);
  const start = Math.max(0, Math.floor(offset / ROW_HEIGHT) - OVERSCAN);
  const end = Math.min(logs.length, Math.ceil((offset + bodyHeight) / ROW_HEIGHT) + OVERSCAN);
  return logs.slice(start, end).map((log, index) => ({ log, top: (start + index) * ROW_HEIGHT }));
});

function onScroll(event: Event) {
  scrollTop.value = (event.target as HTMLElement).scrollTop;
}

/** 表格内时间：MM-DD HH:mm:ss.SSS，完整时间放在 title */
function tableTime(timestamp: number) {
  return formatDateTime(timestamp).slice(5);
}

function severityLabel(log: LogDto) {
  return log.severity === "UNSPECIFIED" ? "—" : log.severity;
}

/** 参考数据模型建议：同时展示短级别名与源头 severityText */
function severityTitle(log: LogDto) {
  if (!log.severityText) return `${log.severity} · ${log.severityNumber}`;
  return `${severityLabel(log)} (${log.severityText}) · ${log.severityNumber}`;
}

/** 表格内容单行展示：折叠换行与连续空白 */
function singleLine(body: string) {
  return body.replace(/\s+/g, " ").trim();
}
</script>

<template>
  <div ref="viewport" class="log-viewport" tabindex="0" aria-label="日志表格" @scroll="onScroll">
    <div class="log-inner">
      <div class="log-head log-grid" role="row">
        <span>时间</span>
        <span>级别</span>
        <span>日志内容</span>
        <span>Trace ID</span>
        <span>Span ID</span>
      </div>
      <div class="log-spacer" :style="{ height: `${logs.length * ROW_HEIGHT}px` }">
        <button
          v-for="{ log, top } in visibleRows"
          :key="log.id"
          type="button"
          class="log-row log-grid"
          :style="{ top: `${top}px` }"
          @click="emit('select', log)"
        >
          <span class="mono timestamp" :title="formatDateTime(log.timestamp)">{{
            tableTime(log.timestamp)
          }}</span>
          <span class="severity-cell">
            <span
              class="severity"
              :class="log.severity.toLowerCase()"
              :title="severityTitle(log)"
              >{{ severityLabel(log) }}</span
            >
          </span>
          <span class="body" :title="log.body">{{ singleLine(log.body) || "—" }}</span>
          <span class="mono id" :title="log.traceId || '无 Trace ID'">{{
            log.traceId || "—"
          }}</span>
          <span class="mono id" :title="log.spanId || '无 Span ID'">{{ log.spanId || "—" }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.log-viewport {
  flex: 1;
  min-height: 0;
  overflow: auto;
  overscroll-behavior: contain;
  outline: none;
  border-top: 1px solid #e6edf4;
}
.log-inner {
  position: relative;
  min-width: 860px;
}
.log-grid {
  display: grid;
  grid-template-columns: 148px 86px minmax(260px, 1fr) 190px 128px;
  align-items: center;
  column-gap: 0;
  padding: 0 12px;
  text-align: left;
  font-size: 12px;
}
.log-head {
  position: sticky;
  top: 0;
  z-index: 2;
  height: 36px;
  background: #f3f7fb;
  color: #516a82;
  font-weight: 600;
  border-bottom: 1px solid #e6edf4;
}
.log-spacer {
  position: relative;
}
.log-row {
  position: absolute;
  left: 0;
  right: 0;
  height: 36px;
  border: 0;
  border-bottom: 1px solid #edf2f6;
  background: #fff;
  color: #304863;
  font-family: inherit;
  white-space: nowrap;
}
.log-row:hover {
  background: #edf5ff;
}
.log-row > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.timestamp {
  color: #4b6681;
  font-size: 11px;
}
.severity-cell {
  display: flex;
  align-items: center;
}
.severity {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 48px;
  padding: 1px 6px;
  border-radius: 4px;
  font-family: var(--mono);
  font-size: 11px;
  font-weight: 600;
  line-height: 1.5;
  color: #4a6078;
  background: #eef3f8;
}
.severity.trace {
  color: #5c6b7c;
  background: #f0f3f7;
}
.severity.debug {
  color: #3f5f93;
  background: #eaf1fc;
}
.severity.info {
  color: #126369;
  background: #e6f5f4;
}
.severity.warn {
  color: #8a5a10;
  background: #fdf3e2;
}
.severity.error {
  color: #a83b2b;
  background: #fdecea;
}
.severity.fatal {
  color: #fff;
  background: #b02a37;
}
.severity.unspecified {
  color: #6b7b8c;
  background: #f2f5f8;
}
.body {
  padding-right: 12px;
  color: #22384f;
}
.id {
  color: #5b7188;
  font-size: 11px;
  padding-right: 8px;
}
</style>
