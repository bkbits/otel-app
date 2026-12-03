<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { Input } from "antdv-next";
import { ChevronDown, ListFilter, Search, X } from "@lucide/vue";
import { useTelemetryStore } from "@/stores/telemetry";

const store = useTelemetryStore();
const search = shallowRef("");
const open = shallowRef(new Set(["otel.status_code", "deployment.environment"]));
const loaded = shallowRef(new Set<string>());
const pending = shallowRef(new Set<string>());

const activeCount = computed(() =>
  Object.values(store.filters.attributes).reduce((count, values) => count + values.length, 0),
);

const groups = computed(() => {
  const query = search.value?.trim().toLowerCase() ?? "";
  return [...store.attributeKeys]
    .sort((a, b) => a.localeCompare(b))
    .flatMap((key) => {
      const selected = store.filters.attributes[key] ?? [];
      const values = new Set([...(store.attributeValues[key] ?? []), ...selected]);
      const options = [...values].filter(
        (value) =>
          key.toLowerCase().includes(query) ||
          value.toLowerCase().includes(query) ||
          selected.includes(value),
      );
      // 键名命中搜索时，即使取值尚未加载也保留分组
      return options.length || key.toLowerCase().includes(query) ? [{ key, options }] : [];
    });
});

/** 懒加载属性取值，失败时保持空列表（store 内部已记录错误） */
async function loadValues(key: string) {
  if (loaded.value.has(key) || pending.value.has(key)) return;
  pending.value = new Set(pending.value).add(key);
  try {
    await store.loadAttributeValues(key);
    loaded.value = new Set(loaded.value).add(key);
  } catch {
    // 取值接口失败时静默处理
  } finally {
    const next = new Set(pending.value);
    next.delete(key);
    pending.value = next;
  }
}

async function toggle(key: string) {
  const next = new Set(open.value);
  const expanding = !next.has(key);
  if (expanding) next.add(key);
  else next.delete(key);
  open.value = next;
  if (expanding) await loadValues(key);
}

function setValue(key: string, value: string, checked: boolean) {
  const current = store.filters.attributes[key] ?? [];
  const values = checked ? [...current, value] : current.filter((entry) => entry !== value);
  if (values.length) store.filters.attributes[key] = values;
  else delete store.filters.attributes[key];
}

function clear() {
  for (const key of Object.keys(store.filters.attributes)) delete store.filters.attributes[key];
}

// 搜索时预取键名命中的取值，最多 20 个键，避免请求过多
watch(search, async (value) => {
  const query = value?.trim().toLowerCase() ?? "";
  if (!query) return;
  const keys = store.attributeKeys.filter((key) => key.toLowerCase().includes(query)).slice(0, 20);
  await Promise.all(keys.map((key) => loadValues(key)));
});

/** 加载已展开键的取值 */
async function loadOpenValues() {
  const keys = [...open.value].filter((key) => store.attributeKeys.includes(key));
  await Promise.all(keys.map((key) => loadValues(key)));
}

// 时间范围变化后已缓存的取值失效，重新加载已展开的键
watch([() => store.start, () => store.end], async () => {
  loaded.value = new Set();
  await loadOpenValues();
});

// 属性键列表就绪后自动加载默认展开键的取值
watch(() => store.attributeKeys, loadOpenValues, { immediate: true });
</script>

<template>
  <aside class="surface facets" aria-labelledby="attribute-title">
    <div class="facet-heading">
      <span class="heading-icon"><ListFilter :size="17" /></span>
      <h2 id="attribute-title">属性筛选</h2>
      <button v-if="activeCount" type="button" class="clear" @click="clear">
        <X :size="13" />清除
      </button>
    </div>
    <div class="search-field">
      <Input
        v-model:value="search"
        placeholder="搜索属性或值"
        aria-label="搜索属性或值"
        allow-clear
      >
        <template #prefix><Search :size="15" class="search-icon" /></template>
      </Input>
    </div>
    <div v-if="!groups.length" class="empty">没有匹配的属性</div>
    <div v-for="group in groups" :key="group.key" class="group">
      <button
        type="button"
        class="group-title"
        :aria-expanded="open.has(group.key) || !!search?.trim()"
        @click="toggle(group.key)"
      >
        <ChevronDown :size="14" :class="{ closed: !open.has(group.key) && !search?.trim() }" />
        <span class="mono">{{ group.key }}</span>
        <span class="option-count">{{
          store.filters.attributes[group.key]?.length || group.options.length
        }}</span>
      </button>
      <div v-if="open.has(group.key) || search?.trim()" class="group-options">
        <div v-if="!group.options.length" class="loading">
          {{ pending.has(group.key) ? "加载中…" : "无可选值" }}
        </div>
        <label v-for="value in group.options" :key="value">
          <input
            type="checkbox"
            :checked="store.filters.attributes[group.key]?.includes(value)"
            @change="setValue(group.key, value, ($event.target as HTMLInputElement).checked)"
          />
          <span class="mono">{{ value }}</span>
        </label>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.facets {
  align-self: start;
  overflow: hidden;
}
.facet-heading {
  display: flex;
  align-items: center;
  min-height: 55px;
  padding: 0 15px;
  gap: 9px;
}
.heading-icon,
.search-icon {
  color: #55738e;
}
h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
}
.clear {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  margin-left: auto;
  border: 0;
  background: transparent;
  color: var(--primary);
  font-size: 12px;
}
.search-field {
  padding: 0 14px 15px;
}
.group {
  border-top: 1px solid #eaf0f5;
}
.group-title {
  display: flex;
  align-items: center;
  gap: 7px;
  border: 0;
  background: #fff;
  color: var(--ink);
  width: 100%;
  min-height: 39px;
  padding: 0 12px;
  text-align: left;
  font-size: 11.5px;
}
.group-title:hover {
  background: #f6f9fc;
}
.group-title svg {
  flex: none;
  color: #58738e;
}
.closed {
  transform: rotate(-90deg);
}
.group-title .mono {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.option-count {
  margin-left: auto;
  color: #567085;
  font-size: 11px;
  background: #edf3f8;
  border-radius: 5px;
  padding: 1px 5px;
}
.group-options {
  padding: 0 13px 8px 32px;
}
.group-options label {
  display: flex;
  align-items: center;
  min-height: 26px;
  gap: 7px;
  cursor: pointer;
  font-size: 11.5px;
}
.group-options input {
  margin: 0;
  accent-color: var(--primary);
}
.loading {
  color: var(--muted);
  font-size: 11.5px;
  padding: 4px 0;
}
.empty {
  padding: 0 14px 16px;
  color: var(--muted);
  font-size: 13px;
}
</style>
