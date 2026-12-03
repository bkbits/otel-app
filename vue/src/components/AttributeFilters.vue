<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { Input } from "antdv-next";
import { ChevronDown, ListFilter, Search, X } from "@lucide/vue";
import type { TelemetryRecord } from "@/telemetry/sample";

const { records } = defineProps<{ records: readonly TelemetryRecord[] }>();
const selected = defineModel<Record<string, string[]>>({ required: true });
const search = shallowRef("");
const open = shallowRef(new Set(["otel.status_code", "deployment.environment"]));

const groups = computed(() => {
  const catalog = new Map<string, Map<string, number>>();
  for (const record of records) {
    for (const [key, value] of Object.entries(record.attributes)) {
      const values = catalog.get(key) ?? new Map<string, number>();
      values.set(value, (values.get(value) ?? 0) + 1);
      catalog.set(key, values);
    }
  }
  for (const [key, selectedValues] of Object.entries(selected.value)) {
    const values = catalog.get(key) ?? new Map<string, number>();
    for (const value of selectedValues) {
      if (!values.has(value)) values.set(value, 0);
    }
    catalog.set(key, values);
  }
  const query = search.value?.trim().toLowerCase() ?? "";
  return [...catalog]
    .sort(([a], [b]) => a.localeCompare(b))
    .flatMap(([key, values]) => {
      const options = [...values].filter(
        ([value]) =>
          key.toLowerCase().includes(query) ||
          value.toLowerCase().includes(query) ||
          selected.value[key]?.includes(value),
      );
      return options.length ? [{ key, options }] : [];
    });
});
const activeCount = computed(() =>
  Object.values(selected.value).reduce((count, values) => count + values.length, 0),
);

function toggle(key: string) {
  const next = new Set(open.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  open.value = next;
}

function setValue(key: string, value: string, checked: boolean) {
  const next = { ...selected.value };
  const current = next[key] ?? [];
  const values = checked ? [...current, value] : current.filter((entry) => entry !== value);
  if (values.length) next[key] = values;
  else delete next[key];
  selected.value = next;
}
</script>

<template>
  <aside class="surface facets" aria-labelledby="attribute-title">
    <div class="facet-heading">
      <span class="heading-icon"><ListFilter :size="17" /></span>
      <h2 id="attribute-title">属性筛选</h2>
      <button v-if="activeCount" type="button" class="clear" @click="selected = {}">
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
        <span class="option-count">{{ selected[group.key]?.length || group.options.length }}</span>
      </button>
      <div v-if="open.has(group.key) || search?.trim()" class="group-options">
        <label v-for="[value, count] in group.options" :key="value">
          <input
            type="checkbox"
            :checked="selected[group.key]?.includes(value)"
            @change="setValue(group.key, value, ($event.target as HTMLInputElement).checked)"
          />
          <span class="mono">{{ value }}</span>
          <span class="occurrences">{{ count }}</span>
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
.occurrences {
  margin-left: auto;
  color: var(--muted);
  font-size: 11px;
}
.empty {
  padding: 0 14px 16px;
  color: var(--muted);
  font-size: 13px;
}
</style>
