<script setup lang="ts">
import type { FlameChartNodes } from "flame-chart-js";
import { useChartCanvas } from "./useChartCanvas";

const { nodes, height = 255 } = defineProps<{ nodes: FlameChartNodes; height?: number }>();
const data = () => ({ data: nodes });
useChartCanvas(
  data,
  (chart, { data }) => chart.setNodes(data),
  data,
  () => height,
);
</script>

<template>
  <div ref="host" class="chart"><canvas ref="canvas" role="img" aria-label="Span 火焰图" /></div>
</template>

<style scoped>
.chart {
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 7px;
}
canvas {
  display: block;
}
</style>
