<script setup lang="ts">
import { onMounted, ref } from "vue";
import {
  Alert,
  Button,
  InputNumber,
  InputPassword,
  Popconfirm,
  Select,
  Spin,
  Switch,
  Tag,
  message,
} from "antdv-next";
import { CirclePlus, Plug, Star, Trash2 } from "@lucide/vue";
import {
  createProvider,
  deleteProvider,
  fetchProviders,
  setDefaults,
  testProvider,
  updateProvider,
} from "@/api";
import { apiErrorMessage } from "@/api/http";
import type { ProviderInput } from "@/api/types";

/** 页面内的模型草稿（`id` 为 null 表示尚未保存） */
interface ModelDraft {
  id: number | null;
  name: string;
  displayName: string;
  contextLength: number | null;
  maxOutputTokens: number | null;
  supportsImages: boolean;
  isDefault: boolean;
}

/** 页面内的 provider 草稿 */
interface ProviderDraft {
  id: number | null;
  name: string;
  kind: string;
  baseUrl: string;
  /** 新输入的密钥；留空表示保持原密钥不变 */
  apiKey: string;
  enabled: boolean;
  isDefault: boolean;
  hasKey: boolean;
  keyHint: string;
  models: ModelDraft[];
  saving: boolean;
  testing: boolean;
  testResult: { ok: boolean; text: string } | null;
}

const kindOptions = [
  { value: "openai", label: "OpenAI 兼容（/chat/completions）" },
  { value: "anthropic", label: "Anthropic 兼容（/messages）" },
];

const drafts = ref<ProviderDraft[]>([]);
const loading = ref(true);

onMounted(() => void load());

/** 拉取配置并重建草稿（保存后同样调用，保持 id 与密钥提示同步） */
async function load() {
  loading.value = true;
  try {
    const data = await fetchProviders();
    drafts.value = data.providers.map((provider) => ({
      id: provider.id,
      name: provider.name,
      kind: provider.kind,
      baseUrl: provider.baseUrl,
      apiKey: "",
      enabled: provider.enabled,
      isDefault: provider.isDefault,
      hasKey: provider.hasKey,
      keyHint: provider.keyHint,
      models: provider.models.map((model) => ({
        id: model.id,
        name: model.name,
        displayName: model.displayName,
        contextLength: model.contextLength,
        maxOutputTokens: model.maxOutputTokens,
        supportsImages: model.supportsImages,
        isDefault: model.isDefault,
      })),
      saving: false,
      testing: false,
      testResult: null,
    }));
  } catch (error) {
    message.error(apiErrorMessage(error, "加载模型配置失败"));
  } finally {
    loading.value = false;
  }
}

function addProvider() {
  drafts.value.push({
    id: null,
    name: "",
    kind: "openai",
    baseUrl: "",
    apiKey: "",
    enabled: true,
    isDefault: !drafts.value.length,
    hasKey: false,
    keyHint: "",
    models: [emptyModel(drafts.value.length === 0)],
    saving: false,
    testing: false,
    testResult: null,
  });
}

function emptyModel(isDefault: boolean): ModelDraft {
  return {
    id: null,
    name: "",
    displayName: "",
    contextLength: 0,
    maxOutputTokens: 0,
    supportsImages: false,
    isDefault,
  };
}

function addModel(draft: ProviderDraft) {
  draft.models.push(emptyModel(!draft.models.length));
}

function removeModel(draft: ProviderDraft, index: number) {
  const removed = draft.models[index];
  draft.models.splice(index, 1);
  if (removed?.isDefault && draft.models[0]) {
    draft.models[0].isDefault = true;
  }
}

function payload(draft: ProviderDraft): ProviderInput {
  return {
    name: draft.name.trim(),
    kind: draft.kind,
    baseUrl: draft.baseUrl.trim(),
    apiKey: draft.apiKey.trim() || undefined,
    enabled: draft.enabled,
    models: draft.models.map((model) => ({
      id: model.id ?? undefined,
      name: model.name.trim(),
      displayName: model.displayName.trim(),
      contextLength: model.contextLength ?? 0,
      maxOutputTokens: model.maxOutputTokens ?? 0,
      supportsImages: model.supportsImages,
      isDefault: model.isDefault,
    })),
  };
}

async function save(draft: ProviderDraft) {
  const body = payload(draft);
  if (!body.name) {
    message.warning("请填写服务商名称");
    return;
  }
  if (body.models.some((model) => !model.name)) {
    message.warning("每个模型的模型名不能为空");
    return;
  }
  draft.saving = true;
  try {
    if (draft.id === null) {
      const id = await createProvider(body);
      const isFirst = drafts.value.filter((item) => item.id !== null).length === 0;
      if (draft.isDefault || isFirst)
        await setDefaults(id, body.models.find((m) => m.isDefault)?.id);
    } else {
      await updateProvider(draft.id, body);
    }
    message.success("已保存");
    await load();
  } catch (error) {
    message.error(apiErrorMessage(error, "保存失败"));
  } finally {
    draft.saving = false;
  }
}

async function remove(draft: ProviderDraft) {
  if (draft.id === null) {
    const index = drafts.value.indexOf(draft);
    if (index >= 0) drafts.value.splice(index, 1);
    return;
  }
  try {
    await deleteProvider(draft.id);
    message.success("已删除");
    await load();
  } catch (error) {
    message.error(apiErrorMessage(error, "删除失败"));
  }
}

async function markProviderDefault(draft: ProviderDraft) {
  for (const item of drafts.value) item.isDefault = item === draft;
  if (draft.id === null) {
    message.info("保存后生效");
    return;
  }
  try {
    await setDefaults(draft.id, draft.models.find((model) => model.isDefault)?.id ?? undefined);
    message.success("已设为默认");
    await load();
  } catch (error) {
    message.error(apiErrorMessage(error, "设置默认失败"));
  }
}

async function markModelDefault(draft: ProviderDraft, target: ModelDraft) {
  for (const model of draft.models) model.isDefault = model === target;
  if (!draft.isDefault || draft.id === null || target.id === null) {
    message.info("已选择，保存后生效");
    return;
  }
  try {
    await setDefaults(draft.id, target.id);
    message.success("已设为默认模型");
  } catch (error) {
    message.error(apiErrorMessage(error, "设置默认模型失败"));
  }
}

/** 连通性测试：未保存的草稿用页面内的值覆盖请求参数 */
async function test(draft: ProviderDraft) {
  draft.testing = true;
  draft.testResult = null;
  try {
    const result = await testProvider({
      providerId: draft.id ?? undefined,
      kind: draft.kind,
      baseUrl: draft.baseUrl.trim() || undefined,
      apiKey: draft.apiKey.trim() || undefined,
      model: draft.models.find((model) => model.isDefault)?.name.trim() || undefined,
    });
    draft.testResult = {
      ok: true,
      text: `${result.provider} / ${result.model} 可用，耗时 ${result.elapsedMs} ms：${result.reply.slice(0, 200)}`,
    };
  } catch (error) {
    draft.testResult = { ok: false, text: apiErrorMessage(error, "测试失败") };
  } finally {
    draft.testing = false;
  }
}
</script>

<template>
  <main class="settings-page">
    <section class="page-heading" aria-labelledby="settings-title">
      <div class="heading-text">
        <h1 id="settings-title">模型设置</h1>
        <p>配置 OpenAI / Anthropic 兼容的服务商与模型；分析智能体使用默认服务商的默认模型。</p>
      </div>
      <Button type="primary" @click="addProvider">
        <template #icon><CirclePlus :size="15" /></template>新增服务商
      </Button>
    </section>
    <div class="provider-scroll">
      <div v-if="loading" class="placeholder"><Spin /> 正在加载配置…</div>
      <div v-else-if="!drafts.length" class="placeholder">
        还没有服务商。点击「新增服务商」填写 baseUrl、密钥与模型后保存。
      </div>
      <section
        v-for="(draft, index) in drafts"
        :key="draft.id ?? `new-${index}`"
        class="surface provider-card"
        :class="{ default: draft.isDefault }"
      >
        <header class="card-head">
          <input
            v-model="draft.name"
            class="text-input name-input"
            placeholder="服务商名称，如 CSU"
          />
          <Tag :color="draft.kind === 'anthropic' ? 'purple' : 'blue'">{{
            draft.kind === "anthropic" ? "anthropic" : "openai"
          }}</Tag>
          <Button
            size="small"
            :type="draft.isDefault ? 'primary' : 'default'"
            :ghost="draft.isDefault"
            @click="markProviderDefault(draft)"
          >
            <template #icon><Star :size="13" /></template
            >{{ draft.isDefault ? "默认服务商" : "设为默认" }}
          </Button>
          <label class="enabled">
            <Switch v-model:checked="draft.enabled" size="small" /><span>启用</span>
          </label>
          <div class="card-actions">
            <Button size="small" :loading="draft.testing" @click="test(draft)">
              <template #icon><Plug :size="13" /></template>测试连接
            </Button>
            <Button size="small" type="primary" :loading="draft.saving" @click="save(draft)"
              >保存</Button
            >
            <Popconfirm
              title="删除该服务商及其模型配置？"
              ok-text="删除"
              cancel-text="取消"
              :ok-button-props="{ danger: true }"
              @confirm="remove(draft)"
            >
              <Button size="small" danger>
                <template #icon><Trash2 :size="13" /></template>
              </Button>
            </Popconfirm>
          </div>
        </header>
        <div class="field-grid">
          <label class="field">
            <span>协议类型</span>
            <Select v-model:value="draft.kind" :options="kindOptions" :virtual="false" />
          </label>
          <label class="field">
            <span>Base URL</span>
            <input
              v-model="draft.baseUrl"
              class="text-input"
              placeholder="https://api.example.com/v1"
            />
          </label>
          <label class="field">
            <span>API Key</span>
            <InputPassword
              v-model:value="draft.apiKey"
              :placeholder="draft.hasKey ? `已配置 ${draft.keyHint}，留空则不修改` : 'sk-...'"
              autocomplete="off"
            />
          </label>
        </div>
        <div class="models">
          <div class="model-row model-head">
            <span>默认</span><span>模型名</span><span>展示名</span><span>上下文长度</span
            ><span>最大输出</span><span>图片</span><span />
          </div>
          <div
            v-for="(model, position) in draft.models"
            :key="model.id ?? `new-model-${position}`"
            class="model-row"
          >
            <label class="default-cell">
              <input
                type="radio"
                :name="`default-model-${index}`"
                :checked="model.isDefault"
                @change="markModelDefault(draft, model)"
              />
            </label>
            <input v-model="model.name" class="text-input" placeholder="如 DeepSeek" />
            <input v-model="model.displayName" class="text-input" placeholder="留空用模型名" />
            <InputNumber v-model:value="model.contextLength" :min="0" :step="1024" />
            <InputNumber v-model:value="model.maxOutputTokens" :min="0" :step="1024" />
            <label class="switch-cell">
              <Switch v-model:checked="model.supportsImages" size="small" />
            </label>
            <Button size="small" type="text" danger @click="removeModel(draft, position)">
              <template #icon><Trash2 :size="13" /></template>
            </Button>
          </div>
          <Button size="small" class="add-model" @click="addModel(draft)">
            <template #icon><CirclePlus :size="13" /></template>新增模型
          </Button>
        </div>
        <Alert
          v-if="draft.testResult"
          class="test-result"
          :type="draft.testResult.ok ? 'success' : 'error'"
          show-icon
          :message="draft.testResult.ok ? '连接正常' : '连接失败'"
          :description="draft.testResult.text"
        />
      </section>
    </div>
  </main>
</template>

<style scoped>
:global(#app:has(.settings-page)) {
  min-width: 860px;
}
.settings-page {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  height: calc(max(600px, 100dvh) - var(--topbar-height));
  gap: 10px;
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
.provider-scroll {
  min-height: 0;
  overflow: auto;
  display: grid;
  gap: 10px;
  align-content: start;
  padding-right: 2px;
}
.placeholder {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 22px;
  color: var(--muted);
  font-size: 13px;
  background: var(--surface);
  border: 1px dashed var(--line);
  border-radius: 12px;
}
.provider-card {
  display: grid;
  gap: 10px;
  padding: 12px 14px 14px;
}
.provider-card.default {
  border-color: #a9c8ef;
  box-shadow: inset 3px 0 0 var(--primary);
}
.card-head {
  display: flex;
  align-items: center;
  gap: 9px;
  flex-wrap: wrap;
}
input.name-input {
  width: 210px;
}
.text-input {
  width: 100%;
  min-height: 32px;
  padding: 0 11px;
  border: 1px solid #d9d9d9;
  border-radius: 6px;
  background: #fff;
  color: inherit;
}
.text-input:hover {
  border-color: #4096ff;
}
.text-input:focus {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 2px #105cc71f;
}
.enabled {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 12.5px;
}
.card-actions {
  margin-left: auto;
  display: flex;
  gap: 6px;
}
.field-grid {
  display: grid;
  grid-template-columns: minmax(210px, 0.9fr) minmax(240px, 1.4fr) minmax(220px, 1.1fr);
  gap: 10px;
}
.field {
  display: grid;
  gap: 4px;
  min-width: 0;
}
.field > span {
  font-size: 12px;
  font-weight: 600;
  color: #526b84;
}
.models {
  display: grid;
  gap: 6px;
  padding-top: 4px;
  border-top: 1px solid #e8eff6;
}
.model-row {
  display: grid;
  grid-template-columns: 44px minmax(130px, 1fr) minmax(120px, 0.9fr) 132px 122px 56px 34px;
  gap: 8px;
  align-items: center;
}
.model-head {
  font-size: 11.5px;
  font-weight: 600;
  color: #5b7b95;
}
.default-cell,
.switch-cell {
  display: grid;
  place-items: center;
}
.default-cell input {
  accent-color: var(--primary);
  width: 15px;
  height: 15px;
}
.add-model {
  justify-self: start;
}
.test-result {
  margin-top: 2px;
}
</style>
