<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  shallowRef,
  useTemplateRef,
} from "vue";
import { Alert, Button, Input, Select, Spin, Switch, Tag, Tooltip, message } from "antdv-next";
import {
  Bot,
  Brain,
  CircleAlert,
  Cpu,
  Eraser,
  SendHorizontal,
  Sparkles,
  TriangleAlert,
  User,
  Zap,
} from "@lucide/vue";
import { ResizeObserver } from "@juggle/resize-observer";
import MarkdownRender from "markstream-vue";
import "markstream-vue/index.css";
import { agentChatStream, agentReset, fetchAgentStatus } from "@/api";
import { apiErrorMessage } from "@/api/http";
import type { AgentStatusResponse, AgentToolCall, ReasoningEffort } from "@/api/types";
import { useTelemetryStore } from "@/stores/telemetry";

/** 一次工具调用的展示状态：`toolStarted` 先建条目，`tool` 再补齐结果 */
interface ToolStep {
  name: string;
  args: unknown;
  state: "running" | "done";
  ok?: boolean;
  elapsedMs?: number;
  resultPreview?: string;
}

/** 一条对话消息（助手消息带推理、工具步骤与用量） */
interface ChatMessage {
  role: "user" | "assistant";
  content: string;
  reasoning: string;
  steps: ToolStep[];
  /** 助手消息是否仍在流式增量中 */
  streaming?: boolean;
  /** 推理过程是否展开：流式思考时自动展开，思考完成（开始输出正文或调用工具）后自动折叠 */
  reasoningOpen?: boolean;
  error?: string;
  meta?: {
    provider: string;
    model: string;
    elapsedMs: number;
    totalTokens: number | null;
    reasoningTokens: number | null;
  };
}

const store = useTelemetryStore();
const status = shallowRef<AgentStatusResponse | null>(null);
const statusLoading = shallowRef(true);
const messages = ref<ChatMessage[]>([]);
const input = shallowRef("");
const sending = shallowRef(false);
const conversationId = shallowRef<string | undefined>();
/** 是否把分析页当前的服务与时间区间作为数据范围随提问发出 */
const attachScope = shallowRef(true);
/** 思考等级：default 表示不指定（由服务端默认） */
const effort = shallowRef<string>("default");
const effortOptions = [
  { value: "default", label: "默认" },
  { value: "minimal", label: "极简" },
  { value: "low", label: "低" },
  { value: "medium", label: "中" },
  { value: "high", label: "高" },
  { value: "xhigh", label: "极高" },
  { value: "max", label: "最高" },
];
const scroller = useTemplateRef<HTMLElement>("scroller");
const content = useTemplateRef<HTMLElement>("content");
/** 是否自动跟随最新内容：用户上滚时停止，回到底部自动恢复 */
const follow = shallowRef(true);
/** 最近一次程序化滚动的落点，用于区分用户自己的滚动 */
let lastPinnedTop = -1;
let resumeTimer = 0;
let observer: ResizeObserver | null = null;

const scope = computed(() => ({
  service: store.service || undefined,
  startMs: store.start || undefined,
  endMs: store.end || undefined,
}));
const scopeText = computed(() =>
  attachScope.value
    ? `${scope.value.service ?? "全部服务"} · ${new Date(store.start).toLocaleString()} ~ ${new Date(store.end).toLocaleString()}`
    : "不附带（由智能体自行确定范围）",
);
const ready = computed(() => status.value?.ready === true);
const suggestions = [
  "最近一小时最慢的操作有哪些？给出关键数据与原因判断。",
  "哪些操作的错误率最高？结合错误属性的取值分析。",
  "挑一条最慢的链路，分析它的耗时构成并给出优化建议。",
];

onMounted(() => {
  void loadStatus();
  // 内容高度变化（增量文本、工具明细展开等）后重新贴底，避免只跟随一次
  const element = content.value;
  if (!element) return;
  observer = new ResizeObserver(() => {
    if (follow.value) pinToBottom();
  });
  observer.observe(element);
});

onBeforeUnmount(() => {
  observer?.disconnect();
  observer = null;
  window.clearTimeout(resumeTimer);
});

async function loadStatus() {
  statusLoading.value = true;
  try {
    status.value = await fetchAgentStatus();
  } catch (error) {
    message.error(apiErrorMessage(error, "获取智能体状态失败"));
  } finally {
    statusLoading.value = false;
  }
}

async function scrollToBottom() {
  await nextTick();
  pinToBottom();
}

function pinToBottom() {
  const element = scroller.value;
  if (!element) return;
  element.scrollTop = element.scrollHeight;
  lastPinnedTop = element.scrollTop;
}

/** 当前是否已贴在底部 */
function atBottom() {
  const element = scroller.value;
  if (!element) return true;
  return element.scrollHeight - element.scrollTop - element.clientHeight < 60;
}

/** 滚轮是否落在表格/工具结果等内部可滚动区域上（这种情况不该影响对话的跟随） */
function insideNestedScroller(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false;
  for (let node: HTMLElement | null = target; node && node !== scroller.value;) {
    const style = getComputedStyle(node);
    if (
      (style.overflowY === "auto" || style.overflowY === "scroll") &&
      node.scrollHeight > node.clientHeight
    ) {
      return true;
    }
    node = node.parentElement;
  }
  return false;
}

/** 滚轮/触控板上滚：立即暂停跟随；下滚松手后若停在底部则恢复（不依赖 scrollTop 的更新时机） */
function onWheel(event: WheelEvent) {
  if (insideNestedScroller(event.target)) return;
  window.clearTimeout(resumeTimer);
  if (event.deltaY < 0) {
    follow.value = false;
    return;
  }
  resumeTimer = window.setTimeout(() => {
    follow.value = atBottom();
  }, 220);
}

/** 拖动滚动条等非滚轮滚动：落点与上次程序化贴底一致则忽略，否则按用户滚动更新 */
function onScroll() {
  const element = scroller.value;
  if (!element) return;
  if (Math.abs(element.scrollTop - lastPinnedTop) < 1) return;
  follow.value = atBottom();
}

let lastFollow = 0;
/** 增量期间跟随滚动：只在用户主动上滚后停止，最多每 80ms 触发一次 */
function followStream(force = false) {
  if (force) follow.value = true;
  else if (!follow.value) return;
  const now = performance.now();
  if (!force && now - lastFollow < 80) return;
  lastFollow = now;
  void scrollToBottom();
}

/** 内部可滚动区域的跟随状态（折叠卡片正文、工具输出等） */
interface StickyEntry {
  state: { height: number; frame: number };
  observer: MutationObserver;
}

const stickyEntries = new WeakMap<HTMLElement, StickyEntry>();

/** details 折叠时子元素仍有布局尺寸，必须用 checkVisibility 判断是否真的渲染 */
function isRendered(element: HTMLElement) {
  return typeof element.checkVisibility === "function" ? element.checkVisibility() : true;
}

/**
 * 折叠卡片正文、工具输出等内部可滚动区域：追加新内容时，若该区域当时已贴底则跟随到最底部。
 * 折叠（未渲染）期间不做判定，用户上滚后也不会被拉回底部。
 */
const vStickBottom = {
  mounted(el: HTMLElement) {
    const state = { height: el.scrollHeight, frame: 0 };
    const observer = new MutationObserver(() => {
      // 重新排程，避免上一帧被后台节流吞掉后再也不执行
      if (state.frame) cancelAnimationFrame(state.frame);
      state.frame = requestAnimationFrame(() => {
        state.frame = 0;
        if (!isRendered(el)) return;
        const height = el.scrollHeight;
        if (height <= state.height + 1) {
          state.height = height;
          return;
        }
        // 内容变高不会改变 scrollTop，所以用“追加前”的高度判断当时是否贴底
        const atBottom = el.scrollTop + el.clientHeight >= state.height - 20;
        state.height = height;
        if (atBottom) el.scrollTop = height;
      });
    });
    observer.observe(el, { childList: true, characterData: true, subtree: true });
    stickyEntries.set(el, { state, observer });
  },
  unmounted(el: HTMLElement) {
    const entry = stickyEntries.get(el);
    if (!entry) return;
    if (entry.state.frame) cancelAnimationFrame(entry.state.frame);
    entry.observer.disconnect();
    stickyEntries.delete(el);
  },
};

/** 仍在执行中的工具调用数量 */
function runningSteps(steps: ToolStep[]) {
  return steps.filter((step) => step.state === "running").length;
}

/** 把工具结果落到对应的进行中步骤上，没有对应步骤则补一条 */
function applyToolRecord(steps: ToolStep[], record: AgentToolCall) {
  let step = steps.find((item) => item.state === "running" && item.name === record.name);
  if (!step) {
    step = { name: record.name, args: record.args, state: "running" };
    steps.push(step);
  }
  step.args = record.args;
  step.state = "done";
  step.ok = record.ok;
  step.elapsedMs = record.elapsedMs;
  step.resultPreview = record.resultPreview;
}

async function send(text?: string) {
  const content = (text ?? input.value).trim();
  if (!content || sending.value) return;
  input.value = "";
  const draft = reactive<ChatMessage>({
    role: "assistant",
    content: "",
    reasoning: "",
    steps: [],
    reasoningOpen: false,
    streaming: true,
  });
  messages.value.push({ role: "user", content, reasoning: "", steps: [] });
  messages.value.push(draft);
  sending.value = true;
  followStream(true);
  try {
    await agentChatStream(
      {
        conversationId: conversationId.value,
        message: content,
        scope: attachScope.value ? scope.value : undefined,
        reasoningEffort: effort.value === "default" ? undefined : (effort.value as ReasoningEffort),
      },
      {
        onEvent: (event) => {
          switch (event.type) {
            case "start":
              conversationId.value = event.conversationId;
              break;
            case "reasoning":
              draft.reasoning += event.text;
              draft.reasoningOpen = true;
              break;
            case "delta":
              draft.content += event.text;
              draft.reasoningOpen = false;
              followStream();
              break;
            case "toolStarted":
              draft.steps.push({ name: event.name, args: event.args, state: "running" });
              draft.reasoningOpen = false;
              followStream();
              break;
            case "tool":
              applyToolRecord(draft.steps, event.record);
              followStream();
              break;
            case "done":
              // 以服务端的完整回复为准（可能含前置文本被重试的情况）
              draft.content = event.reply || draft.content;
              draft.reasoningOpen = false;
              draft.meta = {
                provider: event.provider,
                model: event.model,
                elapsedMs: event.elapsedMs,
                totalTokens: event.totalTokens,
                reasoningTokens: event.reasoningTokens,
              };
              break;
            case "error":
              draft.error = event.message;
              break;
          }
        },
      },
    );
  } catch (error) {
    draft.error = apiErrorMessage(error, "分析失败，请稍后重试");
  } finally {
    draft.streaming = false;
    draft.reasoningOpen = false;
    sending.value = false;
    followStream(true);
  }
}

async function clearConversation() {
  if (conversationId.value) {
    try {
      await agentReset(conversationId.value);
    } catch {
      // 会话清空失败不影响本地清空
    }
  }
  conversationId.value = undefined;
  messages.value = [];
}

function formatArgs(args: unknown): string {
  try {
    return JSON.stringify(args, null, 2) ?? String(args);
  } catch {
    return String(args);
  }
}

/** 把结构化文本包成 markdown 代码块（围栏比内容中最长的反引号串更长，避免提前闭合） */
function codeFence(text: string, language = "json") {
  const longest = [...text.matchAll(/`+/g)].reduce(
    (max, match) => Math.max(max, match[0].length),
    0,
  );
  const fence = "`".repeat(Math.max(3, longest + 1));
  return `${fence}${language}\n${text}\n${fence}`;
}
</script>

<template>
  <main class="agent-page">
    <section class="page-heading" aria-labelledby="agent-title">
      <div class="heading-text">
        <h1 id="agent-title">分析智能体</h1>
        <p>内置遥测分析工具的性能分析员：只会基于本系统采集的数据作答，系统提示词由服务端固定。</p>
      </div>
      <div class="model-info">
        <Spin v-if="statusLoading" size="small" />
        <template v-else-if="status">
          <Tag :color="ready ? 'blue' : 'red'">
            <Cpu :size="12" />{{
              ready ? `${status.providerName} / ${status.modelDisplayName}` : "未就绪"
            }}
          </Tag>
          <span class="model-meta">
            上下文 {{ status.contextLength ?? "—" }} · 最大输出
            {{ status.maxOutputTokens ?? "—" }} · {{ status.toolCount }} 个内置工具{{
              status.supportsImages ? " · 支持图片" : ""
            }}
          </span>
          <Button size="small" @click="loadStatus">刷新</Button>
          <Button size="small" :disabled="!messages.length" @click="clearConversation">
            <template #icon><Eraser :size="13" /></template>新会话
          </Button>
        </template>
      </div>
    </section>
    <Alert
      v-if="status && !ready"
      type="warning"
      show-icon
      :message="status.readyReason ?? '尚未配置默认 provider / 模型'"
    >
      <template #description>
        请先到 <RouterLink to="/settings">模型设置</RouterLink> 添加服务商、模型，并设为默认。
      </template>
    </Alert>
    <section
      ref="scroller"
      class="conversation"
      aria-label="对话记录"
      @scroll.passive="onScroll"
      @wheel.passive="onWheel"
    >
      <div ref="content" class="conversation-inner">
        <div v-if="!messages.length" class="empty-conversation">
          <Sparkles :size="26" />
          <strong>问一个性能问题开始分析</strong>
          <span>智能体会先调用内置工具取数，再给出带数据的结论。</span>
          <div class="suggestions">
            <button
              v-for="item in suggestions"
              :key="item"
              type="button"
              class="suggestion"
              @click="send(item)"
            >
              {{ item }}
            </button>
          </div>
        </div>
        <article
          v-for="(item, index) in messages"
          :key="index"
          class="message"
          :class="item.role"
          :aria-label="item.role === 'user' ? '提问' : '分析结果'"
        >
          <header class="message-head">
            <component :is="item.role === 'user' ? User : Bot" :size="14" />
            <span>{{ item.role === "user" ? "我" : "性能分析员" }}</span>
            <span v-if="item.meta" class="message-meta mono">
              {{ item.meta.provider }} / {{ item.meta.model }} ·
              {{ (item.meta.elapsedMs / 1000).toFixed(1) }}s ·
              {{ item.meta.totalTokens ?? "—" }} tokens
              <template v-if="item.meta.reasoningTokens">
                （推理 {{ item.meta.reasoningTokens }}）
              </template>
            </span>
          </header>
          <details v-if="item.reasoning" class="reasoning" :open="item.reasoningOpen">
            <summary><Brain :size="13" />推理过程</summary>
            <div class="reasoning-body markdown-panel" v-stick-bottom>
              <MarkdownRender
                mode="chat"
                :content="item.reasoning"
                :final="!item.streaming"
                :fade="false"
              />
            </div>
          </details>
          <details v-if="item.steps.length" class="tool-calls">
            <summary>
              <Wrench :size="13" />工具调用 {{ item.steps.length }} 次
              <span v-if="runningSteps(item.steps)" class="tool-running"
                ><Spin size="small" />执行中</span
              >
            </summary>
            <ol class="tool-steps">
              <li v-for="(step, position) in item.steps" :key="position">
                <div class="tool-head">
                  <span class="tool-name mono">{{ step.name }}</span>
                  <span v-if="step.state === 'running'" class="tool-running"
                    ><Spin size="small" />调用中</span
                  >
                  <span v-else class="tool-time mono">{{ step.elapsedMs }} ms</span>
                  <span v-if="step.ok === false" class="tool-fail"
                    ><CircleAlert :size="12" />失败</span
                  >
                </div>
                <div class="tool-args markdown-panel" v-stick-bottom>
                  <MarkdownRender
                    mode="chat"
                    :content="codeFence(formatArgs(step.args))"
                    :final="true"
                    :fade="false"
                  />
                </div>
                <div v-if="step.resultPreview" class="tool-result markdown-panel" v-stick-bottom>
                  <MarkdownRender
                    mode="chat"
                    :content="codeFence(step.resultPreview)"
                    :final="true"
                    :fade="false"
                  />
                </div>
              </li>
            </ol>
          </details>
          <div v-if="item.role === 'user'" class="message-markdown markdown-panel">
            <MarkdownRender mode="chat" :content="item.content" :final="true" :fade="false" />
          </div>
          <div v-else-if="item.content" class="message-markdown markdown-panel">
            <MarkdownRender
              mode="chat"
              :content="item.content"
              :final="!item.streaming"
              :fade="false"
            />
          </div>
          <div v-if="item.streaming && !item.content && !item.steps.length" class="pending">
            <Spin size="small" />正在分析…
          </div>
          <div v-if="item.error" class="message-error">
            <TriangleAlert :size="14" /><span>{{ item.error }}</span>
          </div>
        </article>
      </div>
    </section>
    <footer class="composer">
      <div class="composer-head">
        <label class="scope-toggle">
          <Switch v-model:checked="attachScope" size="small" :disabled="sending" />
          <span>附带分析页当前范围</span>
        </label>
        <span class="scope-text mono">{{ scopeText }}</span>
        <span class="effort-pick">
          <Tooltip title="思考等级：越高推理越深入，耗时与 token 消耗也越多">
            <span class="effort-label"><Zap :size="12" />思考等级</span>
          </Tooltip>
          <Select
            v-model:value="effort"
            :options="effortOptions"
            :virtual="false"
            size="small"
            :disabled="sending"
            aria-label="思考等级"
          />
        </span>
        <span class="composer-hint">Ctrl + Enter 发送</span>
      </div>
      <div class="composer-row">
        <Input.TextArea
          v-model:value="input"
          :auto-size="{ minRows: 3, maxRows: 8 }"
          :disabled="sending || !ready"
          :placeholder="
            ready ? '描述你想分析的性能问题…' : '请先在「模型设置」完成 provider 与默认模型配置'
          "
          @keydown.ctrl.enter.prevent="send()"
          @keydown.meta.enter.prevent="send()"
        />
        <Button
          type="primary"
          size="large"
          :loading="sending"
          :disabled="!ready || !input.trim()"
          @click="send()"
        >
          <template #icon><SendHorizontal :size="15" /></template>发送
        </Button>
      </div>
    </footer>
  </main>
</template>

<style scoped>
:global(#app:has(.agent-page)) {
  min-width: 860px;
}
.agent-page {
  display: flex;
  flex-direction: column;
  height: calc(max(600px, 100dvh) - var(--topbar-height));
  gap: 8px;
  padding: 10px var(--page-gutter) 12px;
  overflow: clip;
}
.page-heading {
  display: flex;
  justify-content: space-between;
  align-items: flex-end;
  gap: 12px;
  flex-wrap: wrap;
}
.heading-text h1 {
  margin: 0;
  font-size: 22px;
  letter-spacing: -0.45px;
}
.heading-text p {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: 12.5px;
}
.model-info {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.model-meta {
  color: var(--muted);
  font-size: 12px;
}
.conversation {
  flex: 1 1 auto;
  min-height: 0;
  overflow: auto;
  padding: 12px 14px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 12px;
}
.conversation-inner {
  display: grid;
  gap: 10px;
  align-content: start;
}
.empty-conversation {
  min-height: 180px;
  display: grid;
  justify-items: center;
  align-content: center;
  gap: 7px;
  color: var(--muted);
  font-size: 13px;
  text-align: center;
}
.empty-conversation strong {
  color: var(--ink);
  font-size: 14px;
}
.suggestions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  justify-content: center;
  margin-top: 8px;
}
.suggestion {
  border: 1px solid var(--line);
  border-radius: 999px;
  background: #f6faff;
  color: #2b5480;
  padding: 6px 12px;
  font-size: 12.5px;
}
.suggestion:hover {
  border-color: var(--primary);
  color: var(--primary);
}
.message {
  display: grid;
  gap: 6px;
  padding: 10px 12px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: #fbfdff;
}
.message.user {
  background: #eef5ff;
  border-color: #d3e3f8;
}
.message-head {
  display: flex;
  align-items: center;
  gap: 7px;
  color: #3c5e83;
  font-size: 12.5px;
  font-weight: 600;
}
.message-meta {
  margin-left: auto;
  color: var(--muted);
  font-weight: 400;
  font-size: 11.5px;
}
.message-markdown {
  font-size: 13px;
  white-space: normal;
}
/* markdown 渲染区（回答 / 推理 / 工具输出）：统一收敛到页面配色与聊天字号。
   变量必须写在渲染器自己的 `.markstream-vue` 根节点上：容器自带同名声明，靠继承无效 */
.markdown-panel :deep(.markstream-vue) {
  --ms-foreground: 212 48% 23%;
  --ms-muted-foreground: 209 20% 44%;
  --ms-muted: 210 57% 97%;
  --ms-border: 210 35% 90%;
  --ms-info: 215 85% 42%;
  --ms-radius: 6px;
  --ms-font-mono: var(--mono);
  --markstream-code-font-family: var(--mono);
  --ms-text-body: 13px;
  --ms-leading-body: 1.7;
  --ms-text-h1: 17px;
  --ms-text-h2: 16px;
  --ms-text-h3: 15px;
  --ms-text-h4: 14px;
  --ms-flow-paragraph-y: 0.7em;
  --ms-flow-list-y: 0.6em;
  --ms-flow-table-y: 1em;
  --ms-flow-codeblock-y: 0.8em;
  --ms-flow-heading-2-mt: 1.1em;
  --ms-flow-heading-3-mt: 0.9em;
  --code-bg: #fbfdff;
  --code-border: #e3ecf5;
}
.reasoning-body.markdown-panel :deep(.markstream-vue),
.tool-args.markdown-panel :deep(.markstream-vue),
.tool-result.markdown-panel :deep(.markstream-vue) {
  --ms-text-body: 11.5px;
  --ms-leading-body: 1.6;
  --ms-flow-paragraph-y: 0.5em;
  --ms-flow-codeblock-y: 0;
}
.reasoning {
  font-size: 12px;
}
.reasoning summary {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: #4a6784;
  cursor: pointer;
  list-style: none;
}
.reasoning summary::-webkit-details-marker {
  display: none;
}
.reasoning-body {
  margin-top: 5px;
  padding: 6px 8px;
  background: #f4f8fc;
  border: 1px solid #e3ecf5;
  border-radius: 6px;
  color: #526b83;
  max-height: 220px;
  overflow: auto;
}
.message-error {
  display: flex;
  align-items: center;
  gap: 6px;
  color: #a3341f;
  font-size: 12.5px;
}
.tool-calls {
  font-size: 12px;
}
.tool-calls > summary {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: #4a6784;
  cursor: pointer;
  list-style: none;
}
.tool-calls > summary::-webkit-details-marker {
  display: none;
}
.tool-calls .tool-steps {
  margin-top: 6px;
}
.tool-steps {
  margin: 0;
  padding-left: 18px;
  display: grid;
  gap: 6px;
  font-size: 12px;
}
.tool-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tool-name {
  color: #1b4f91;
  font-weight: 600;
}
.tool-time {
  color: var(--muted);
}
.tool-running {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--muted);
}
.tool-fail {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: #a3341f;
}
.tool-args,
.tool-result {
  margin-top: 3px;
  max-height: 150px;
  overflow: auto;
  border-radius: 6px;
}
.pending {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 12.5px;
}
.composer {
  flex: 0 0 auto;
  display: grid;
  align-content: start;
  gap: 6px;
  padding: 8px 10px;
  background: var(--surface);
  border: 1px solid var(--line);
  border-radius: 12px;
}
.composer-head {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 12px;
  color: var(--muted);
  flex-wrap: wrap;
}
.scope-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.scope-text {
  color: #3d5a79;
}
.effort-pick {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.effort-label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.effort-pick :deep(.ant-select) {
  min-width: 88px;
}
.composer-hint {
  margin-left: auto;
}
.composer-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: end;
  gap: 10px;
}
</style>
