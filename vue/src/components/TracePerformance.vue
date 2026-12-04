<script setup lang="ts">
import { computed, h, shallowRef } from "vue";
import { Segmented, Select } from "antdv-next";
import { ChartNoAxesGantt, Flame } from "@lucide/vue";
import { formatTime } from "@/telemetry/format";
import type { TelemetryRecord } from "@/stores/telemetry";
import TraceCharts from "./TraceCharts.vue";

const { traces, activeId } = defineProps<{
  traces: readonly TelemetryRecord[];
  activeId: string | undefined;
}>();
const emit = defineEmits<{ select: [traceId: string] }>();
const mode = shallowRef("waterfall");
const modes = [
  { label: "性能瀑布图", value: "waterfall", icon: h(ChartNoAxesGantt, { size: 14 }) },
  { label: "火焰图", value: "flame", icon: h(Flame, { size: 14 }) },
];
const root = computed(() => traces.find((trace) => trace.traceId === activeId) ?? traces[0]);
const options = computed(() =>
  traces.map((trace) => ({
    value: trace.traceId,
    label: `${trace.operation}  ·  ${formatTime(trace.timestamp, "second")}  ·  ${trace.duration ?? 0} ms`,
  })),
);
</script>

<template>
  <section class="surface performance" aria-labelledby="performance-title">
    <div class="performance-head">
      <h2 id="performance-title">追踪性能</h2>
      <Segmented v-model:value="mode" :options="modes" :disabled="!root" aria-label="性能视图" />
    </div>
    <div v-if="root" class="performance-content">
      <div class="trace-selector">
        <label for="performance-trace">追踪</label>
        <Select
          id="performance-trace"
          class="trace-select"
          :value="root.traceId"
          :options="options"
          :virtual="false"
          @update:value="typeof $event === 'string' && emit('select', $event)"
        />
      </div>
      <TraceCharts :root="root" :mode="mode" />
    </div>
    <p v-else class="empty">当前筛选结果中没有可绘制的 Span。</p>
  </section>
</template>

<style scoped>
.performance {
  padding: 14px 18px 16px;
}
.performance-head,
.trace-selector {
  display: flex;
  align-items: center;
  gap: 10px;
}
.performance-head {
  justify-content: space-between;
  flex-wrap: wrap;
  margin-bottom: 11px;
}
.performance-head h2 {
  margin: 0;
  font-size: 16px;
}
.trace-selector {
  margin-bottom: 10px;
}
.trace-selector label {
  color: var(--muted);
  font-size: 12px;
  white-space: nowrap;
}
.trace-select {
  width: min(100%, 470px);
  min-width: 0;
  font-family: var(--mono);
}
.empty {
  margin: 0;
  padding: 18px 0;
  border-top: 1px solid var(--line);
  color: var(--muted);
  font-size: 13px;
}
@media (max-width: 540px) {
  .performance {
    padding: 12px;
  }
}
</style>
