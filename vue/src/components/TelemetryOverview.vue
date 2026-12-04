<script setup lang="ts">
import { computed } from "vue";
import { AlertTriangle, AudioLines, Clock3, Layers } from "@lucide/vue";
import { formatTime } from "@/telemetry/format";

const { start, end, summary } = defineProps<{
  start: number;
  end: number;
  summary: { spans: number; events: number; errors: number; p95?: number | undefined };
}>();

const metrics = computed(() => [
  { label: "Span 数", value: summary.spans, icon: Layers, tone: "span" },
  { label: "Event 数", value: summary.events, icon: AudioLines, tone: "event" },
  {
    label: "P95 耗时",
    value: summary.p95 ?? "—",
    unit: summary.p95 === undefined ? "" : "ms",
    icon: Clock3,
    tone: "time",
  },
  { label: "错误记录", value: summary.errors, icon: AlertTriangle, tone: "error" },
]);
</script>

<template>
  <section class="surface overview" aria-labelledby="overview-title">
    <div class="overview-head">
      <h2 id="overview-title">遥测概览</h2>
      <div class="range mono">
        {{ formatTime(start, "minute") }} – {{ formatTime(end, "minute") }}
      </div>
    </div>
    <div class="metrics">
      <div v-for="metric in metrics" :key="metric.label" class="metric" :class="metric.tone">
        <div class="metric-icon"><component :is="metric.icon" :size="14" /></div>
        <div class="metric-content">
          <div class="metric-label">{{ metric.label }}</div>
          <div
            class="metric-value mono"
            :title="`${metric.value}${metric.unit ? ` ${metric.unit}` : ''}`"
          >
            {{ metric.value }}<small v-if="metric.unit">{{ metric.unit }}</small>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.overview {
  container-type: inline-size;
  padding: 5px 10px;
}
.overview-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
}
h2 {
  margin: 0;
  font-size: 14px;
}
.range {
  font-size: 11px;
  color: #4d6680;
  white-space: nowrap;
  background: #f1f5fa;
  border-radius: 5px;
  padding: 2px 5px;
}
.metrics {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  margin-top: 4px;
}
.metric {
  display: flex;
  gap: 6px;
  align-items: center;
  min-width: 0;
  padding-inline: 6px;
  border-left: 1px solid #e8eef4;
}
.metric:first-child {
  padding-left: 0;
  border: 0;
}
.metric-icon {
  display: grid;
  place-items: center;
  background: #eaf2ff;
  color: #2865b7;
  width: 24px;
  height: 24px;
  border-radius: 7px;
  flex: none;
}
.event .metric-icon {
  background: #e6f5f4;
  color: #147e81;
}
.time .metric-icon {
  background: #f0edff;
  color: #6450a4;
}
.error .metric-icon {
  background: #fff0ea;
  color: #aa4e37;
}
.metric-content {
  display: flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
}
.metric-label {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
}
.metric-value {
  color: var(--ink);
  font-size: 15px;
  font-weight: 700;
  line-height: 1.15;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.metric-value small {
  margin-left: 4px;
  font-size: 11px;
  color: var(--muted);
  font-weight: 500;
}
@container (max-width: 680px) {
  .metric-icon {
    display: none;
  }
}
</style>
