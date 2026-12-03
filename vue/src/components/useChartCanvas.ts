import { FlameChart, type FlameChartOptions } from "flame-chart-js";
import { onBeforeUnmount, onMounted, useTemplateRef, watch, type WatchSource } from "vue";

type ChartData = Pick<FlameChartOptions, "data" | "waterfall">;

export function useChartCanvas<T extends ChartData>(
  data: WatchSource<T>,
  update: (chart: FlameChart, data: T) => void,
  getInitialData: () => T,
  height: () => number,
) {
  const host = useTemplateRef<HTMLDivElement>("host");
  const canvas = useTemplateRef<HTMLCanvasElement>("canvas");
  let chart: FlameChart | undefined;
  let observer: ResizeObserver | undefined;

  function resize() {
    const width = host.value?.clientWidth ?? 0;
    if (width > 0) chart?.resize(width, height());
  }

  onMounted(() => {
    if (!host.value || !canvas.value) return;
    canvas.value.width = Math.max(1, host.value.clientWidth);
    canvas.value.height = height();
    chart = new FlameChart({
      canvas: canvas.value,
      ...getInitialData(),
      settings: {
        headers: { waterfall: "Span 时间线", flameChart: "Span 层级" },
        options: { timeUnits: "ms" },
        styles: {
          main: {
            backgroundColor: "#f8fbff",
            blockHeight: 25,
            font: "12px Consolas, monospace",
            headerColor: "#eaf1fa",
            headerStrokeColor: "#dce5ee",
          },
          timeGrid: { color: "#d8e4f1" },
          waterfallPlugin: { defaultHeight: "flexible" },
        },
      },
    });
    chart.hotkeys(false);
    observer = new ResizeObserver(resize);
    observer.observe(host.value);
  });

  watch(data, (value) => {
    if (!chart) return;
    update(chart, value);
    resize();
  });

  onBeforeUnmount(() => {
    observer?.disconnect();
    chart?.interactionsEngine.destroy();
    chart?.removeAllListeners();
  });
}
