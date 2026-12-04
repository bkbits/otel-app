<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { Input, InputNumber } from "antdv-next";
import { ChevronDown, ListFilter, Search, X } from "@lucide/vue";
import { useTelemetryStore } from "@/stores/telemetry";

const store = useTelemetryStore();
const search = shallowRef("");
const open = shallowRef(new Set(["otel.status_code", "deployment.environment"]));
const loaded = shallowRef(new Set<string>());
const pending = shallowRef(new Set<string>());
/** 预加载上限与并发数，避免属性过多时一次打满接口 */
const PRELOAD_LIMIT = 40;
const PRELOAD_CONCURRENCY = 4;

const activeCount = computed(() => {
  const selected = Object.values(store.filters.attributes).reduce(
    (count, values) => count + values.length,
    0,
  );
  const ranges = Object.keys(store.filters.attributeRanges).length;
  const searches = Object.values(store.filters.attributeSearch).filter((query) =>
    query?.trim(),
  ).length;
  return selected + ranges + searches;
});

/** `_ns` 结尾的属性是纳秒数值，用范围筛选代替单值筛选 */
function isRangeKey(key: string) {
  return key.endsWith("_ns");
}

const groups = computed(() => {
  const query = search.value?.trim().toLowerCase() ?? "";
  return [...store.attributeKeys]
    .sort((a, b) => a.localeCompare(b))
    .flatMap((key) => {
      const range = isRangeKey(key);
      const selected = store.filters.attributes[key] ?? [];
      const values = new Set([...(store.attributeValues[key] ?? []), ...selected]);
      const options = [...values].filter(
        (value) => !query || value.toLowerCase().includes(query) || selected.includes(value),
      );
      // 未加载取值时也保留分组，便于直接输入范围或模糊条件
      const keyMatches = !query || key.toLowerCase().includes(query);
      return keyMatches || options.length || (range && !query) ? [{ key, options, range }] : [];
    });
});

/** 取值未加载完成前用 ? 占位，避免显示成 0 */
function groupCount(group: { key: string; options: string[] }) {
  const selected = store.filters.attributes[group.key]?.length ?? 0;
  if (selected) return String(selected);
  if (!loaded.value.has(group.key)) return "?";
  return String(group.options.length);
}

/** 懒加载属性取值，失败时保持未加载状态以便重试 */
async function loadValues(key: string): Promise<boolean> {
  if (isRangeKey(key) || loaded.value.has(key)) return true;
  if (pending.value.has(key)) return false;
  pending.value = new Set(pending.value).add(key);
  try {
    const ok = await store.loadAttributeValues(key);
    if (ok) loaded.value = new Set(loaded.value).add(key);
    return ok;
  } finally {
    const next = new Set(pending.value);
    next.delete(key);
    pending.value = next;
  }
}

/** 预加载属性取值，避免分组计数与可选值长期显示为空 */
async function preloadValues() {
  const candidates = [...new Set([...open.value, ...store.attributeKeys])].filter(
    (key) => !isRangeKey(key),
  );
  const keys = candidates.slice(0, PRELOAD_LIMIT);
  for (let index = 0; index < keys.length; index += PRELOAD_CONCURRENCY) {
    await Promise.all(keys.slice(index, index + PRELOAD_CONCURRENCY).map((key) => loadValues(key)));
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

function setSearchValue(key: string, value: string) {
  if (value?.trim()) store.filters.attributeSearch[key] = value;
  else delete store.filters.attributeSearch[key];
}

function rangeBound(key: string, bound: "min" | "max") {
  return store.filters.attributeRanges[key]?.[bound];
}

function setRangeBound(key: string, bound: "min" | "max", value: string | number | null) {
  const next = { ...(store.filters.attributeRanges[key] ?? {}) };
  const numeric = value === null || value === "" ? Number.NaN : Number(value);
  if (Number.isFinite(numeric)) next[bound] = numeric;
  else delete next[bound];
  if (next.min === undefined && next.max === undefined) delete store.filters.attributeRanges[key];
  else store.filters.attributeRanges[key] = next;
}

function clear() {
  for (const key of Object.keys(store.filters.attributes)) delete store.filters.attributes[key];
  for (const key of Object.keys(store.filters.attributeRanges))
    delete store.filters.attributeRanges[key];
  for (const key of Object.keys(store.filters.attributeSearch))
    delete store.filters.attributeSearch[key];
}

// 搜索时补加载尚未加载的取值，保证按取值搜索也能命中
watch(search, async (value) => {
  if (!value?.trim()) return;
  const keys = store.attributeKeys
    .filter((key) => !isRangeKey(key) && !loaded.value.has(key))
    .slice(0, 20);
  await Promise.all(keys.map((key) => loadValues(key)));
});

// 时间范围变化后取值缓存失效，重新预加载
watch([() => store.start, () => store.end], async () => {
  loaded.value = new Set();
  await preloadValues();
});

// 属性键列表就绪后预加载取值
watch(() => store.attributeKeys, preloadValues, { immediate: true });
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
    <div class="facet-list" tabindex="0" role="region" aria-label="属性列表">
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
          <span v-if="!group.range" class="option-count">{{ groupCount(group) }}</span>
          <span v-else class="option-count range-hint">范围</span>
        </button>
        <div v-if="open.has(group.key) || search?.trim()" class="group-options">
          <template v-if="group.range">
            <div class="range-filter">
              <InputNumber
                size="small"
                :value="rangeBound(group.key, 'min')"
                placeholder="最小值"
                aria-label="最小值"
                @update:value="setRangeBound(group.key, 'min', $event)"
              />
              <span class="range-separator">~</span>
              <InputNumber
                size="small"
                :value="rangeBound(group.key, 'max')"
                placeholder="最大值"
                aria-label="最大值"
                @update:value="setRangeBound(group.key, 'max', $event)"
              />
            </div>
          </template>
          <template v-else>
            <div class="value-search">
              <Input
                size="small"
                :value="store.filters.attributeSearch[group.key] ?? ''"
                placeholder="模糊匹配取值"
                aria-label="模糊匹配取值"
                allow-clear
                @update:value="setSearchValue(group.key, $event)"
              />
            </div>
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
          </template>
        </div>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.facets {
  display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  min-height: 0;
  overflow: clip;
}
.facet-list {
  overflow: auto;
  overscroll-behavior: contain;
}
.facet-heading {
  display: flex;
  align-items: center;
  min-height: 40px;
  padding: 0 12px;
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
  padding: 0 10px 8px;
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
.range-hint {
  color: #147e81;
  background: #e8f5f4;
}
.group-options {
  padding: 0 13px 8px 32px;
}
.value-search,
.range-filter {
  display: flex;
  align-items: center;
  gap: 5px;
  margin: 2px 0 6px;
}
.range-separator {
  color: var(--muted);
  font-size: 11.5px;
}
.group-options label {
  display: flex;
  align-items: center;
  min-height: 26px;
  gap: 7px;
  cursor: pointer;
  font-size: 11.5px;
}
.group-options label .mono {
  min-width: 0;
  overflow-wrap: anywhere;
}
.range-filter > :deep(.ant-input-number) {
  flex: 1;
  min-width: 0;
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
