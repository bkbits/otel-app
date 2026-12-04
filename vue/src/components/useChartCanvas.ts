import { ResizeObserver } from "@juggle/resize-observer";
import { FlameChart, type FlameChartOptions } from "flame-chart-js";
import { onBeforeUnmount, onMounted, useTemplateRef, watch } from "vue";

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

const MAX_BLOCK_HEIGHT = 25;
const MIN_BLOCK_HEIGHT = 13;
const OVERVIEW_HEIGHT = 36;
const TIME_RULER_HEIGHT = 22;

function getBlockHeight(height: number, rows: number | undefined) {
  if (!rows) return MAX_BLOCK_HEIGHT;
  // Every chart row has a 1px gap. Keep dense traces readable with the chart's built-in drag navigation.
  const rowSpace = height - OVERVIEW_HEIGHT - TIME_RULER_HEIGHT;
  return Math.max(MIN_BLOCK_HEIGHT, Math.min(MAX_BLOCK_HEIGHT, Math.floor(rowSpace / rows) - 1));
}

function chartSettings(
  blockHeight: number,
  fit: boolean,
): NonNullable<FlameChartOptions["settings"]> {
  return {
    headers: { waterfall: "Span 时间线", flameChart: "Span 层级" },
    options: { timeUnits: "ms" },
    styles: {
      main: {
        backgroundColor: "#f8fbff",
        blockHeight,
        font: `${blockHeight < 18 ? 10 : 12}px Consolas, monospace`,
        headerColor: "#eaf1fa",
        headerStrokeColor: "#dce5ee",
      },
      timeGrid: { color: "#d8e4f1" },
      timeframeSelectorPlugin: fit ? { height: OVERVIEW_HEIGHT } : {},
      waterfallPlugin: { defaultHeight: "flexible" },
    },
  };
}

export function useChartCanvas<T extends ChartData>(
  data: () => T,
  update: (chart: FlameChart, data: T) => void,
  fitRows: () => number | undefined,
) {
  const host = useTemplateRef<HTMLDivElement>("host");
  const canvas = useTemplateRef<HTMLCanvasElement>("canvas");
  let chart: FlameChart | undefined;
  let observer: ResizeObserver | undefined;
  let appliedFit = false;

  function syncSize() {
    const element = host.value;
    const surface = canvas.value;
    if (!element || !surface) return;
    const { clientWidth: width, clientHeight: height } = element;
    if (!width || !height) return;
    const rows = fitRows();
    const fit = rows !== undefined;
    const blockHeight = getBlockHeight(height, rows);

    if (!chart) {
      surface.width = width;
      surface.height = height;
      chart = new FlameChart({
        canvas: surface,
        ...data(),
        settings: chartSettings(blockHeight, fit),
      });
      chart.hotkeys(false);
      enableTooltipFlipping(chart.renderEngine);
    } else {
      const engine = chart.renderEngine;
      // Apply the size before requesting a frame shared with any queued data or settings update.
      if (engine.width !== width || engine.height !== height) {
        engine.resize(width, height);
        chart.render();
      }
      if (engine.blockHeight !== blockHeight || appliedFit !== fit) {
        chart.setSettings(chartSettings(blockHeight, fit));
      }
    }
    appliedFit = fit;
  }

  onMounted(() => {
    if (!host.value) return;
    observer = new (window.ResizeObserver ?? ResizeObserver)(syncSize);
    observer.observe(host.value);
    syncSize();
  });

  watch(
    [data, fitRows],
    ([value]) => {
      if (chart) update(chart, value);
      syncSize();
    },
    { flush: "post" },
  );

  onBeforeUnmount(() => {
    observer?.disconnect();
    chart?.interactionsEngine.destroy();
    chart?.removeAllListeners();
  });
}
