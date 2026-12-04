import { FlameChart, type FlameChartOptions } from "flame-chart-js";
import { onBeforeUnmount, onMounted, useTemplateRef, watch, type WatchSource } from "vue";

type ChartData = Pick<FlameChartOptions, "data" | "waterfall">;

/** tooltip 与鼠标的间距，与 flame-chart-js 默认绘制保持一致 */
const TOOLTIP_GAP = 10;

/**
 * 包装 tooltip 绘制：默认画在鼠标右下方，右侧/底部放不下时翻转到左/上侧，
 * 并夹取到画布范围内，避免贴边时被裁切。
 */
function enableTooltipFlipping(engine: FlameChart["renderEngine"]) {
  const draw = engine.renderTooltipFromData.bind(engine);
  const measurer = document.createElement("canvas").getContext("2d");

  engine.renderTooltipFromData = (fields, mouse) => {
    let textWidth = 0;
    if (measurer) {
      measurer.font = engine.styles.font;
      for (const field of fields) {
        textWidth = Math.max(textWidth, measurer.measureText(field.text).width);
      }
    }
    const padding = engine.blockPaddingLeftRight;
    const boxWidth = textWidth + padding * 4;
    const boxHeight = (engine.charHeight + 2) * fields.length + padding * 2;
    let x = mouse.x + TOOLTIP_GAP;
    let y = mouse.y + TOOLTIP_GAP;
    if (x + boxWidth > engine.width) x = mouse.x - TOOLTIP_GAP - boxWidth;
    if (y + boxHeight > engine.height) y = mouse.y - TOOLTIP_GAP - boxHeight;
    x = Math.max(0, Math.min(x, Math.max(0, engine.width - boxWidth)));
    y = Math.max(0, Math.min(y, Math.max(0, engine.height - boxHeight)));
    // renderTooltipFromData 会自行加上间距，这里先减掉
    draw(fields, { x: x - TOOLTIP_GAP, y: y - TOOLTIP_GAP });
  };
}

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
    enableTooltipFlipping(chart.renderEngine);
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
