<script setup lang="ts">
import { computed } from "vue";
import type { FlameChartNode, Waterfall } from "flame-chart-js";
import type { TelemetryRecord } from "@/stores/telemetry";
import TelemetryFlameChart from "./TelemetryFlameChart.vue";
import TelemetryWaterfall from "./TelemetryWaterfall.vue";
import TraceBranch from "./TraceBranch.vue";

const {
  root,
  selectedId,
  mode,
  fit = false,
} = defineProps<{
  root: TelemetryRecord;
  selectedId?: string;
  mode: string;
  fit?: boolean;
}>();
const colors = ["#a4c8f5", "#9dd9cb", "#d2bef3", "#efd099"];

const timeline = computed(() => {
  const items: Waterfall["items"] = [];
  let levels = 0;

  function mapSpan(span: TelemetryRecord, depth: number): FlameChartNode {
    const start = span.timestamp - root.timestamp;
    const duration = span.duration ?? 0;
    const color =
      span.attributes["otel.status_code"] === "ERROR"
        ? "#f1ae98"
        : (colors[depth % colors.length] ?? "#a4c8f5");
    levels = Math.max(levels, depth + 1);
    items.push({
      name: span.operation,
      timing: { origin: 0, start, end: start + duration },
      intervals: [
        { name: span.operation, color, type: "block", start: "start", end: "end" },
        // A shared invisible extent keeps non-overlapping spans on separate waterfall rows.
        { name: "", color: "transparent", type: "line", start: "origin", end: "end" },
      ],
    });
    return {
      name: span.operation,
      start,
      duration,
      color,
      children: span.children
        ?.filter((child) => child.type === "span")
        .map((child) => mapSpan(child, depth + 1)),
    };
  }

  const nodes = root.type === "span" ? [mapSpan(root, 0)] : [];
  return { nodes, waterfall: { items, intervals: {} } satisfies Waterfall, levels };
});

function chartHeight(rows: number) {
  // The canvas includes the overview strip, time ruler and track header above the spans.
  return Math.min(320, 88 + rows * 26);
}
</script>

<template>
  <TelemetryWaterfall
    v-if="root.type === 'span' && mode === 'waterfall'"
    :key="`waterfall-${root.id}`"
    :waterfall="timeline.waterfall"
    :height="fit ? undefined : chartHeight(timeline.waterfall.items.length)"
    :fit-rows="fit ? timeline.waterfall.items.length : undefined"
  />
  <TelemetryFlameChart
    v-else-if="root.type === 'span' && mode === 'flame'"
    :key="`flame-${root.id}`"
    :nodes="timeline.nodes"
    :height="fit ? undefined : chartHeight(timeline.levels)"
    :fit-rows="fit ? timeline.levels : undefined"
  />
  <ul v-else class="trace-graph" aria-label="追踪图">
    <TraceBranch :node="root" :selected-id="selectedId ?? root.id" />
  </ul>
</template>

<style scoped>
.trace-graph {
  border: 1px solid var(--line);
  background: #f7fafd;
  border-radius: 8px;
  margin: 0;
  padding: 8px;
  list-style: none;
}
</style>
