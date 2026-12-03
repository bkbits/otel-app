export interface TelemetryRecord {
  id: string;
  traceId: string;
  parentId?: string;
  timestamp: number;
  type: "event" | "span";
  target: string;
  operation: string;
  duration?: number;
  attributes: Record<string, string>;
  children?: TelemetryRecord[];
}

export const services = ["checkout-api", "inventory-worker", "notification-api"] as const;
export type ServiceName = (typeof services)[number];

const operations = {
  "checkout-api": [
    ["POST /api/checkout", "checkout::http"],
    ["GET /api/orders/:id", "checkout::http"],
    ["POST /api/payments", "checkout::payments"],
    ["GET /api/cart", "checkout::cart"],
  ],
  "inventory-worker": [
    ["inventory.reserve", "inventory::worker"],
    ["inventory.reconcile", "inventory::jobs"],
    ["inventory.release", "inventory::worker"],
  ],
  "notification-api": [
    ["POST /api/notifications", "notification::http"],
    ["email.deliver", "notification::email"],
    ["webhook.deliver", "notification::webhook"],
  ],
} satisfies Record<ServiceName, [string, string][]>;

export function sampleTrace(
  service: ServiceName,
  timestamp: number,
  index: number,
): TelemetryRecord {
  const variants = operations[service];
  const [operation, target] = variants[index % variants.length] ?? variants[0]!;
  const serviceId = (services.indexOf(service) + 1).toString(16);
  const recordId = (index * 2654435761).toString(16).padStart(15, "0");
  const traceId = `${timestamp.toString(16).padStart(16, "0")}${serviceId}${recordId}`;
  const id = traceId.slice(-16);
  const duration = 48 + ((index * 113 + 241) % 415) + (index % 17 === 9 ? 385 : 0);
  const failed = index % 11 === 9;
  const attributes = {
    "deployment.environment": index % 13 === 7 ? "staging" : "production",
    "cloud.region": index % 5 === 2 ? "ap-southeast-1" : "ap-east-1",
    "otel.status_code": failed ? "ERROR" : "OK",
    ...(operation.includes(" /") ? { "http.response.status_code": failed ? "502" : "200" } : {}),
  };

  if (index % 8 === 3) {
    return {
      id,
      traceId,
      timestamp,
      type: "event",
      target,
      operation: operation.includes(" /") ? "request.received" : "job.received",
      attributes: { ...attributes, "log.level": "INFO" },
    };
  }

  const task =
    service === "checkout-api"
      ? "order.process"
      : service === "inventory-worker"
        ? "stock.update"
        : "message.dispatch";
  const prefix = service.split("-")[0];
  const database: TelemetryRecord = {
    id: `${id}-db`,
    traceId,
    parentId: `${id}-task`,
    timestamp: timestamp + Math.round(duration * 0.31),
    type: "span",
    operation: service === "notification-api" ? "queue.publish" : "db.query",
    target: `${prefix}::repository`,
    duration: Math.round(duration * 0.37),
    attributes: {
      "db.system": service === "notification-api" ? "redis" : "postgresql",
      "otel.status_code": "OK",
    },
  };
  return {
    id,
    traceId,
    timestamp,
    type: "span",
    target,
    operation,
    duration,
    attributes,
    children: [
      {
        id: `${id}-auth`,
        traceId,
        parentId: id,
        timestamp: timestamp + 2,
        type: "span",
        target: `${prefix}::auth`,
        operation: "auth.verify",
        duration: Math.round(duration * 0.12),
        attributes: { "auth.method": "bearer", "otel.status_code": "OK" },
      },
      {
        id: `${id}-task`,
        traceId,
        parentId: id,
        timestamp: timestamp + Math.round(duration * 0.15),
        type: "span",
        target: `${prefix}::service`,
        operation: task,
        duration: Math.round(duration * 0.75),
        attributes: { "otel.status_code": attributes["otel.status_code"] },
        children: [database],
      },
      {
        id: `${id}-event`,
        traceId,
        parentId: id,
        timestamp: timestamp + Math.round(duration * 0.95),
        type: "event",
        target,
        operation: failed ? "request.failed" : "request.completed",
        attributes: {
          "log.level": failed ? "WARN" : "INFO",
          "otel.status_code": attributes["otel.status_code"],
        },
      },
    ],
  };
}

export function seedService(service: ServiceName, now: number): TelemetryRecord[] {
  const roots = Array.from({ length: 58 }, (_, index) => {
    const minute = Math.floor(index / 5) + Math.floor(index / 14);
    const seconds = (index * 7 + 4 + services.indexOf(service) * 3) % 56;
    return sampleTrace(service, now - (minute * 60 + seconds) * 1000, index);
  });
  for (let index = 0; index < 37; index++) {
    roots.push(sampleTrace(service, now - (16 * 60 + index * 111) * 1000, roots.length));
  }
  return roots;
}

export function flattenRecords(roots: readonly TelemetryRecord[]): TelemetryRecord[] {
  return roots.flatMap((record) => [record, ...flattenRecords(record.children ?? [])]);
}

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
