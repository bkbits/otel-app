<script setup lang="ts">
import type { Waterfall } from "flame-chart-js";
import { useChartCanvas } from "./useChartCanvas";

const { waterfall, height, fitRows } = defineProps<{
  waterfall: Waterfall;
  height?: number | undefined;
  fitRows?: number | undefined;
}>();
const data = () => ({ waterfall });
useChartCanvas(
  data,
  (chart, { waterfall }) => chart.setWaterfall(waterfall),
  () => fitRows,
);
</script>

<template>
  <div
    ref="host"
    class="chart"
    :style="{ height: height === undefined ? undefined : `${height + 2}px` }"
  >
    <canvas ref="canvas" role="img" aria-label="性能瀑布图" />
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
