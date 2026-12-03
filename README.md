# otel-server OpenTelemetry统计服务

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
  http `/v1/traces`(目前唯一支持的http对接) 通过 `Authorication: Bearer [appkey]` 授权验证
  grpc 通过 `metadata` 的 `Authorication`的 `[appkey]` 授权验证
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
  appkey: FZHrX67Q7TWRwOCIHbrtYHYt # otel 对接密钥，默认 FZHrX67Q7TWRwOCIHbrtYHYt

database:
  path: ./data/otel.db # SQLite 数据库文件（WAL 模式），默认 ./data/otel.db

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
