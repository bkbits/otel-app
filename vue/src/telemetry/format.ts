import type { TelemetryRecord } from "@/api/types";

export type { TelemetryRecord } from "@/api/types";

/** 时间戳格式化：默认到毫秒，可选 minute / second */
export function formatTime(
  timestamp: number,
  precision: "minute" | "second" | "millisecond" = "millisecond",
) {
  const date = new Date(timestamp);
  const time = date.toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
  if (precision === "minute") return time;
  const seconds = `${time}:${String(date.getSeconds()).padStart(2, "0")}`;
  return precision === "second"
    ? seconds
    : `${seconds}.${String(date.getMilliseconds()).padStart(3, "0")}`;
}

/** 深度优先摊平记录树 */
export function flattenRecords(roots: readonly TelemetryRecord[]): TelemetryRecord[] {
  return roots.flatMap((record) => [record, ...flattenRecords(record.children ?? [])]);
}
