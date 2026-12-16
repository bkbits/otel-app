# oltp-server OpenTelemetry统计服务

兼容 rust tracing 核心的 OpenTelemetry http以及grpc协议的服务端

## 技术栈

### 后端

- rust
- tokio
- axum `https://docs.rs/axum/0.8.9/axum/`
- sa-token-rust 授权框架，文档 `https://github.com/sa-tokens/sa-token-rust/blob/HEAD/README_zh-CN.md`
- tonic grpc库
- rustls[aws-lc-rs]
- serde
- serde_yaml
- serde_json
- rusqlite 数据库，启用WAL，自建时序层，文档 `https://www.sea-ql.org/SeaORM/docs/index`
- rig 智能体框架 `https://docs.rs/rig-core/0.47/rig`，用于分析智能体与工具调用

### 前端

- vite-plus
- bun
- vue3
- antdv-next
- @lucide/vue
- vue-router
- pinia
- axios
- flame-chart-js 性能瀑布图/火焰图绘制库，使用前需要封装成两个通用的vue3组件

## 具备功能

- 前端授权
  `http` 使用 sa-token-rust 的 cookie 授权方式
- 对接授权
  http `/v1/traces`、`/v1/logs` 通过 `Authorication: Bearer [appkey]` 授权验证
  grpc `TraceService`、`LogsService` 通过 `metadata` 的 `Authorication`的 `[appkey]` 授权验证
- 对接信息
  http 可以再headers 中附加，grpc 可以再metadata中附加以下数据
  - service_name 服务名称，用于分类

- 读取配置文件(yml格式)

```yml
server:
  host: 127.0.0.1 # 监听地址，默认 127.0.0.1
  port: 6799 # 监听端口，默认为6799
  cert: ./cert.pem # 证书，默认为空，不使用tls
  key: ./cert.ket # 证书，默认为空，不使用tls

user:
  username: admin # 用户名，默认 admin
  password: admin@123 # 密码, 默认 admin@123
  appkey: FZHrX67Q7TWRwOCIHbrtYHYt # oltp 对接密钥，默认 FZHrX67Q7TWRwOCIHbrtYHYt

database:
  path: ./data/oltp.db # SQLite 数据库文件（WAL 模式），默认 ./data/oltp.db

static_dir: ./vue/dist # 前端静态文件目录，存在时由服务端托管，默认 ./vue/dist
```

- 登录
- 查看分析
  - 按 service_name 分类展示(必选选一个)
  - 筛选条件
    - 模块 AutoComplete target 模糊匹配
    - 操作名 AutoComplete operation_name 模糊匹配
    - 类型 下拉框 event/span 精确匹配
  - 所有属性以及属性可选值，可以搜索属性 ![属性筛选条件](image.bmp)
  - 默认筛选显示过去15分钟的数据
  - 默认不自动刷新，可以启用自动刷新功能(websocket接受后端推送)，自动刷新只追加数据，不会根据时间条件筛选掉过期数据
  - 按时间戳倒叙排序，可以选择正序排列
  - 默认显示 时间戳, type(event/span), target, operation_name，耗时(仅span有值)，可以自行选择添加哪些列显示 (给出一个checkbox列表，列出所有可选值)
  - 查看 水平性能瀑布图、火焰图、追踪图
  - span用树形紧凑表格展示，可以展开显示子span内容，默认是收起状态
  - 由一键展开所有span的按钮功能
  - 可以选择删除以下条件组合的数据(需要弹出popconfirm确认)
    - 按 service_name 筛选或者不筛选
    - 按时间筛选或者不筛选
      - 某个时间段内
      - 某个时间点以前的所有数据
- 日志查看
- OTLP 日志对接（HTTP `/v1/logs`、gRPC `LogsService`），支持 protobuf / JSON 编码与 gzip 压缩
- 按 service_name 分类展示（必选选一个），支持固定时间预设（默认过去 15 分钟）与自定义时间区间
- 支持按归一化级别（TRACE / DEBUG / INFO / WARN / ERROR / FATAL，多选）、日志内容关键词模糊匹配、Trace ID 精确匹配筛选
- 虚拟滚动表格展示时间、级别、日志内容、Trace ID、Span ID；点击行打开日志详情（完整内容、级别文本与数值、观测时间、Scope、全部属性）
- 可选自动刷新（WebSocket 实时推送新增日志）
- 删除数据同时删除匹配的追踪与日志
- 模型设置（数据库持久化）
  - 支持配置多个 OpenAI 兼容（`/chat/completions`）与 Anthropic 兼容（`/messages`）服务商
  - 每个服务商可配置名称、baseUrl、apiKey（仅下发密钥提示）、启用状态、多组模型
  - 每个模型可配置：模型名、展示名、上下文长度、最大输出长度、是否支持图片
  - 可设置默认服务商与默认模型；接口返回密钥时只给出 `keyHint`（如 `sk-a…cdef`）
  - 页面提供「测试连接」，真实发起一次最小问答验证密钥与模型可用性
- 分析智能体（`rig` Agent）
  - 角色固定为「专业软件性能分析员」，**系统提示词由后端固定拼装**（`src/agent/prompt.rs`），前端不可覆盖或修改
  - 提示词约束了职责边界（只回答本系统遥测数据的性能问题，拒绝跑题与改角色）与工作方法（必须先调工具取数再下结论）
  - 内置 12 个只读工具：`list_services`、`service_overview`、`operation_stats`、`attribute_stats`、`slowest_spans`、`error_spans`、`search_records`、`trace_detail`、`attribute_keys`、`attribute_values`、`query_logs`、`current_timestamp`
  - `query_logs` 必须传递 `start_ms`/`end_ms`，单次最多返回 1024 条，超出时返回 `truncated=true` 与匹配条件的日志总条数 `total`；`current_timestamp` 用于获取当前时间戳
  - 支持多轮会话（服务端内存保存历史并按 token 预算裁剪）、可附带分析页当前服务与时间区间作为 `scope`
  - 回答默认走 SSE 流式（`POST /api/agent/chat/stream`）：正文与推理增量实时推送、工具调用即时显示进度；前端用 markdown 流式渲染
  - 页面展示推理过程：思考时自动展开跟随内容，思考完成（开始输出正文或调用工具）后自动折叠
  - 可指定思考等级（`reasoningEffort`：`minimal`/`low`/`medium`/`high`/`xhigh`/`max`），按 provider 类型映射到对应参数；模型不支持该等级时自动忽略
  - 页面展示每轮的工具调用（名称、参数、耗时、结果预览）与 token 用量，工具调用明细默认折叠、由用户按需展开

## 接口一览（新增部分，均需登录态 Cookie）

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/services` | 追踪记录中出现过的服务名 |
| GET | `/api/log-services` | 日志中出现过的全部服务名 |
| GET | `/api/logs` | 日志查询：`service`（必填）、`start`/`end`、`severity`（可重复，归一化级别）、`q`（正文模糊）、`traceId`（精确）、`attr`（`key:value` 可重复）、`order`、`limit` |
| GET | `/api/providers` | 全部服务商（含模型）与默认 provider / 模型 |
| POST | `/api/providers` | 新增服务商（`apiKey` 必填） |
| PUT | `/api/providers/{id}` | 更新服务商；`models` 全量同步，`apiKey` 省略表示不改密钥 |
| DELETE | `/api/providers/{id}` | 删除服务商及其模型 |
| POST | `/api/settings/defaults` | 设置默认 provider 与默认模型 `{ providerId, modelId }` |
| GET | `/api/agent/status` | 默认 provider / 模型、就绪状态、内置工具清单 |
| POST | `/api/agent/test` | 连通性测试 `{ providerId?, kind?, baseUrl?, apiKey?, model? }` |
| POST | `/api/agent/chat` | 提问 `{ conversationId?, message, scope?, reasoningEffort? }`，返回 `reply`、`toolCalls`、token 用量（非流式） |
| POST | `/api/agent/chat/stream` | 同上参数的 SSE 流式版本：事件为 `start`/`reasoning`/`delta`/`toolStarted`/`tool`/`done`/`error` |
| POST | `/api/agent/reset` | 清空会话 `{ conversationId }` |
