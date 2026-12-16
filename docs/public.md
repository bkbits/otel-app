# oltp-app 对接文档（OTLP）

oltp-app 是一个兼容 OpenTelemetry OTLP 协议的遥测数据接收与分析服务：

- 接收 **Traces（追踪）** 与 **Logs（日志）** 数据（暂不支持 Metrics）
- 支持 **OTLP/HTTP**（Protobuf / JSON，支持 gzip）与 **OTLP/gRPC**，两者共用同一端口（默认 `6799`）
- 提供 Web 界面用于查看追踪分析、日志查看、性能瀑布图 / 火焰图与内置分析智能体

---

## 1. 接入信息

### 1.1 端点

默认监听 `127.0.0.1:6799`，可在 `config.yml` 修改 `server.host` / `server.port`。

| 协议 | 信号 | 地址 / 方法 |
| --- | --- | --- |
| OTLP/HTTP | Traces | `POST http://<host>:6799/v1/traces` |
| OTLP/HTTP | Logs | `POST http://<host>:6799/v1/logs` |
| OTLP/gRPC | Traces | `opentelemetry.proto.collector.trace.v1.TraceService/Export` |
| OTLP/gRPC | Logs | `opentelemetry.proto.collector.logs.v1.LogsService/Export` |

gRPC 与 HTTP 共用端口：未配置 TLS 时客户端需使用明文连接（如 gRPC `insecure`）。

### 1.2 鉴权

使用 `config.yml` 中的 `user.appkey` 作为对接密钥（默认值见配置文件，生产环境请务必修改）。

**OTLP/HTTP**：通过请求头携带，推荐标准写法：

```http
Authorization: Bearer <appkey>
```

兼容写法（不推荐新接入使用）：

- 旧拼写头 `Authorication: Bearer <appkey>`
- 省略 `Bearer ` 前缀，直接携带 `<appkey>`

**OTLP/gRPC**：通过 metadata 携带：

```text
authorization: Bearer <appkey>
```

（同样兼容 `authorication` 元数据键以及省略 `Bearer ` 前缀的写法。）

鉴权失败响应：

- HTTP：`401 Unauthorized`，响应体 `{"message":"无效的对接密钥"}`
- gRPC：`UNAUTHENTICATED`，消息 `无效的对接密钥`

### 1.3 service_name（服务分类）

每条追踪记录与日志都会归属到一个服务名，解析优先级如下：

1. HTTP 请求头 / gRPC metadata 中的 `service_name`
2. Resource 属性中的 `service.name`
3. 兜底值 `unknown_service`

说明：

- 推荐在 SDK / Collector 中按标准设置 Resource 的 `service.name`（如 `OTEL_SERVICE_NAME`）。
- 如一次批量上报包含多个资源（多个 `resourceSpans` / `resourceLogs`），设置 `service_name` 头/meta 会将整批数据统一归到该服务。
- Resource 属性（除 `service.name` 外）会合并进入每条记录/日志的 `attributes`；Span / LogRecord 自身的同名属性会覆盖 Resource 属性。

### 1.4 TLS

`config.yml` 同时配置 `server.cert` 与 `server.key` 后，同一端口启用 TLS：

- HTTP 变为 HTTPS：`https://<host>:6799/v1/traces`、`https://<host>:6799/v1/logs`
- gRPC 使用 TLS 连接

未配置证书与私钥时使用明文 HTTP / gRPC。

---

## 2. 协议与编码

### 2.1 OTLP/HTTP

- **请求体编码**由 `Content-Type` 判定：
  - `application/x-protobuf`（或未包含 `json` 的类型）：OTLP Protobuf 二进制编码
  - 包含 `json`（如 `application/json`）：OTLP JSON 编码
- **压缩**：支持 `Content-Encoding: gzip`
- **请求体上限**：64 MiB
- **成功响应**：`200 OK`
  - Protobuf 请求返回 `application/x-protobuf` 编码的 `ExportTraceServiceResponse` / `ExportLogsServiceResponse`
  - JSON 请求返回 `application/json`，未设置的字段（如 `partialSuccess`）会被省略，默认为 `{}`
- **错误响应**：`400 Bad Request` / `401 Unauthorized`，JSON 格式 `{"message":"错误描述"}`

OTLP JSON 注意事项：

- 字段名遵循 OTLP JSON 规范，使用 camelCase（如 `resourceSpans`、`startTimeUnixNano`、`severityText`）
- `traceId` / `spanId` / `parentSpanId` 使用十六进制字符串（不区分大小写，存储时统一转为小写）
- 时间戳（`timeUnixNano` 等 64 位整数）建议使用字符串表示，避免 JSON 数值精度丢失
- `AnyValue` 使用 `{"stringValue":"..."}`、`{"intValue":"..."}`、`{"boolValue":true}`、`{"doubleValue":1.5}`、`{"arrayValue":{"values":[...]}}`、`{"kvlistValue":{"values":[...]}}`、`{"bytesValue":"..."}` 形式

### 2.2 OTLP/gRPC

- 标准 OTLP gRPC 服务：
  - `opentelemetry.proto.collector.trace.v1.TraceService/Export`
  - `opentelemetry.proto.collector.logs.v1.LogsService/Export`
- 单条消息最大 64 MiB（解码与编码均受限）
- 成功返回默认 `ExportTraceServiceResponse` / `ExportLogsServiceResponse`（不包含 `partial_success`）
- 鉴权失败返回 `UNAUTHENTICATED`

---

## 3. 数据映射规则

### 3.1 Traces（追踪）

每个 Span 会转换为一条 `span` 记录，Span 内的每个 Event 会额外转换为一条 `event` 记录。

**Span → record**

| 记录字段 | 来源 |
| --- | --- |
| `service` | 见 1.3 |
| `kind` | `span` |
| `timestamp` | `startTimeUnixNano`（前端以毫秒展示） |
| `endNs` | `endTimeUnixNano` |
| `duration` | `endTimeUnixNano - startTimeUnixNano`（毫秒，保留 3 位小数） |
| `operation` | `span.name` |
| `target` | 属性 `target` → 属性 `code.namespace` → InstrumentationScope 名称 |
| `traceId` | `span.traceId`（十六进制小写） |
| `spanId` | `span.spanId`（十六进制小写） |
| `parentId` | `span.parentSpanId`（十六进制小写，根 Span 为空） |
| `statusCode` | `status.code`：`0` → `UNSET`，`1` → `OK`，`2` → `ERROR`（其他按 `UNSET`） |
| `statusMessage` | `status.message` |
| `scope` | `InstrumentationScope.name` |
| `attributes` | Resource 属性（不含 `service.name`）+ Span 属性，键值均转为字符串 |

**Span Event → record**

| 记录字段 | 来源 |
| --- | --- |
| `kind` | `event` |
| `operation` | `event.name` |
| `timestamp` | `event.timeUnixNano` |
| `duration` | 无（Event 不携带耗时） |
| `parentId` | 所属 Span 的 `spanId` |
| `statusCode` / `statusMessage` | 继承所属 Span |
| `target` | Event 属性 `target` → `code.namespace` → 所属 Span 的 `target` |
| `attributes` | Resource 属性（不含 `service.name`）+ Event 属性 |

**AnyValue 转换**：所有属性值、Event 属性值、日志 body 均转为字符串：

| AnyValue 类型 | 字符串结果 |
| --- | --- |
| String | 原样 |
| Bool | `true` / `false` |
| Int | 十进制字符串 |
| Double | 去掉多余小数位的数字字符串 |
| Bytes | 十六进制字符串 |
| Array | 元素的字符串形式组成的 JSON 数组字符串（元素均为字符串） |
| Kvlist | JSON 对象字符串（值均为字符串） |

### 3.2 Logs（日志）

| 日志字段 | 来源 |
| --- | --- |
| `service` | 见 1.3 |
| `timestamp` | `timeUnixNano` → 缺失（为 0）时回退 `observedTimeUnixNano` → 仍缺失时使用服务端接收时间 |
| `observedTimestamp` | `observedTimeUnixNano` → 缺失时回退 `timestamp` |
| `severity` | 归一化级别，见下表 |
| `severityNumber` | `severityNumber` 原值 |
| `severityText` | `severityText`（去除首尾空白后的原文） |
| `body` | `body` 的 AnyValue 字符串形式 |
| `traceId` / `spanId` | 十六进制小写字符串（缺失时为空） |
| `scope` | `InstrumentationScope.name` |
| `attributes` | Resource 属性（不含 `service.name`）+ LogRecord 属性 |

**级别归一化（`severity`）**，优先由 `severityText` 映射，未识别时按 `severityNumber` 区间归类：

| 归一化级别 | `severityText` 识别（忽略大小写，去除末尾数字） | `severityNumber` 区间 |
| --- | --- | --- |
| `TRACE` | `TRACE`、`TRC`、`FINEST`、`FINER`、`VERBOSE` | 1–4 |
| `DEBUG` | `DEBUG`、`DBG`、`FINE` | 5–8 |
| `INFO` | `INFO`、`INFORMATION`、`INFORMATIONAL`、`NOTICE` | 9–12 |
| `WARN` | `WARN`、`WARNING` | 13–16 |
| `ERROR` | `ERROR`、`ERR`、`SEVERE` | 17–20 |
| `FATAL` | `FATAL`、`CRITICAL`、`CRIT`、`EMERG`、`EMERGENCY`、`ALERT` | 21–24 |
| `UNSPECIFIED` | 无法识别且编号不在以上区间（含 0） | 其他 |

---

## 4. 快速接入

### 4.1 OpenTelemetry SDK（环境变量）

```bash
# OTLP/HTTP（默认 protobuf 编码）
export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:6799
export OTEL_EXPORTER_OTLP_HEADERS="Authorization=Bearer <appkey>"
export OTEL_SERVICE_NAME=order-service
export OTEL_TRACES_EXPORTER=otlp
export OTEL_LOGS_EXPORTER=otlp

# 可选：使用 OTLP/gRPC（与 HTTP 同端口）
export OTEL_EXPORTER_OTLP_PROTOCOL=grpc

# 可选：单独指定完整信号地址（注意 HTTP 为完整路径）
export OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://127.0.0.1:6799/v1/traces
export OTEL_EXPORTER_OTLP_LOGS_ENDPOINT=http://127.0.0.1:6799/v1/logs
```

说明：

- `OTEL_EXPORTER_OTLP_ENDPOINT` 为基地址，SDK 会按信号追加 `/v1/traces`、`/v1/logs`。
- 如需显式指定服务名覆盖，可在 headers 中增加 `service_name`：
  `OTEL_EXPORTER_OTLP_HEADERS="Authorization=Bearer <appkey>,service_name=order-service"`
- 启用 TLS 后将端点改为 `https://`；gRPC 需按 SDK 方式配置 TLS 凭据。

### 4.2 OpenTelemetry Collector

通过 Collector 汇聚后转发到 oltp-app：

```yaml
exporters:
  otlphttp/oltp:
    traces_endpoint: http://127.0.0.1:6799/v1/traces
    logs_endpoint: http://127.0.0.1:6799/v1/logs
    headers:
      Authorization: "Bearer <appkey>"
    compression: gzip
    tls:
      insecure: true

  # 如使用 gRPC：
  # otlp/oltp:
  #   endpoint: 127.0.0.1:6799
  #   headers:
  #     Authorization: "Bearer <appkey>"
  #   tls:
  #     insecure: true

service:
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [otlphttp/oltp]
    logs:
      receivers: [otlp]
      exporters: [otlphttp/oltp]
```

`receivers` 可按现有部署配置（如 `otlp`、`filelog` 等）；`logs` 管线使用日志导出器即可。

### 4.3 直接发送 OTLP/HTTP JSON

**发送一条 Trace**：

```bash
curl -X POST http://127.0.0.1:6799/v1/traces \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <appkey>" \
  -H "service_name: order-service" \
  -d '{
    "resourceSpans": [{
      "resource": {
        "attributes": [
          { "key": "service.name", "value": { "stringValue": "order-service" } }
        ]
      },
      "scopeSpans": [{
        "scope": { "name": "demo" },
        "spans": [{
          "traceId": "5b8efff798038103d269b633813fc60c",
          "spanId": "eee19b7ec3c1b174",
          "parentSpanId": "",
          "name": "GET /orders",
          "kind": 2,
          "startTimeUnixNano": "1760000000000000000",
          "endTimeUnixNano": "1760000000125000000",
          "attributes": [
            { "key": "target", "value": { "stringValue": "orders.http" } },
            { "key": "http.status_code", "value": { "intValue": "200" } }
          ],
          "status": { "code": 1 }
        }]
      }]
    }]
  }'
```

**发送一条 Log**：

```bash
curl -X POST http://127.0.0.1:6799/v1/logs \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <appkey>" \
  -H "service_name: order-service" \
  -d '{
    "resourceLogs": [{
      "resource": {
        "attributes": [
          { "key": "service.name", "value": { "stringValue": "order-service" } }
        ]
      },
      "scopeLogs": [{
        "scope": { "name": "demo" },
        "logRecords": [{
          "timeUnixNano": "1760000000000000000",
          "observedTimeUnixNano": "1760000000000000000",
          "severityNumber": 17,
          "severityText": "ERROR",
          "body": { "stringValue": "payment failed" },
          "traceId": "5b8efff798038103d269b633813fc60c",
          "spanId": "eee19b7ec3c1b174",
          "attributes": [
            { "key": "order.id", "value": { "stringValue": "o-9001" } }
          ]
        }]
      }]
    }]
  }'
```

成功时两者均返回 HTTP `200`，响应体为 `{}`。

---

## 5. 查看数据

发送成功后，使用浏览器访问 `http://127.0.0.1:6799`（默认账号密码见 `config.yml` 的 `user` 配置）：

- **追踪分析**：选择服务与时间区间，查看追踪记录表格、性能瀑布图、火焰图与追踪详情
- **日志查看**：选择服务与时间区间，按级别、关键词、Trace ID 筛选日志，点击行查看详情
- 页面支持可选自动刷新（WebSocket 实时追加新数据）

注意：界面默认时间范围为过去 15 分钟；若发送的时间戳超出范围，请调整页面时间区间后查看。

---

## 6. 配置项（对接相关）

```yml
server:
  host: 127.0.0.1 # 监听地址
  port: 6799 # 监听端口，HTTP 与 gRPC 共用
  cert: # 证书路径，与 key 同时配置时启用 TLS
  key: # 私钥路径

user:
  appkey: FZHrX67Q7TWRwOCIHbrtYHYt # OTLP 对接密钥，生产环境请修改
```

完整配置与功能介绍见仓库根目录 `README.md`。

---

## 7. 常见问题

| 现象 | 排查方向 |
| --- | --- |
| HTTP 401 / gRPC `UNAUTHENTICATED` | 检查 `Authorization: Bearer <appkey>` 与 `config.yml` 的 `user.appkey` 是否一致 |
| HTTP 400 `Protobuf 解析失败` / `JSON 解析失败` | 检查 `Content-Type` 与实际载荷编码是否一致；JSON 使用 camelCase、时间戳字符串、traceId/spanId 十六进制字符串 |
| HTTP 400 `gzip 解压失败` | `Content-Encoding: gzip` 时请确认请求体确为 gzip 压缩数据 |
| 上报成功但界面看不到数据 | 检查 `service_name` 头或 Resource 的 `service.name`；确认服务名出现在服务列表；确认页面时间区间覆盖数据时间戳（默认最近 15 分钟） |
| 服务名归到了 `unknown_service` | 未提供 `service_name` 头且 Resource 未设置 `service.name` |
| gRPC 连接失败 | 确认与服务端同端口（默认 6799）；未启用 TLS 时客户端需使用明文连接；单条消息不超过 64 MiB |
| Metrics 上报失败 | 当前仅支持 Traces 与 Logs，不支持 OTLP Metrics |
| 属性值类型不是预期 | 所有属性值统一转为字符串；数组/键值列表会以 JSON 字符串形式存储 |
