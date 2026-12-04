<script setup lang="ts">
import type { FlameChartNodes } from "flame-chart-js";
import { useChartCanvas } from "./useChartCanvas";

const { nodes, height, fitRows } = defineProps<{
  nodes: FlameChartNodes;
  height?: number | undefined;
  fitRows?: number | undefined;
}>();
const data = () => ({ data: nodes });
useChartCanvas(
  data,
  (chart, { data }) => chart.setNodes(data),
  () => fitRows,
);
</script>

<template>
  <div
    ref="host"
    class="chart"
    :style="{ height: height === undefined ? undefined : `${height + 2}px` }"
  >
    <canvas ref="canvas" role="img" aria-label="Span 火焰图" />
  </div>
</template>

<style scoped>
.chart {
  position: relative;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 7px;
}
canvas {
  position: absolute;
  inset: 0 auto auto 0;
}
</style>
