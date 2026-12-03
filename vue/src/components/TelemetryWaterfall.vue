<script setup lang="ts">
import type { Waterfall } from "flame-chart-js";
import { useChartCanvas } from "./useChartCanvas";

const { waterfall, height = 255 } = defineProps<{ waterfall: Waterfall; height?: number }>();
const data = () => ({ waterfall });
useChartCanvas(
  data,
  (chart, { waterfall }) => chart.setWaterfall(waterfall),
  data,
  () => height,
);
</script>

<template>
  <div ref="host" class="chart"><canvas ref="canvas" role="img" aria-label="水平性能瀑布图" /></div>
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
