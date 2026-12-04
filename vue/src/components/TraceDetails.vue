<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { Drawer, Segmented } from "antdv-next";
import { Route } from "@lucide/vue";
import { flattenRecords, formatTime } from "@/telemetry/format";
import type { TelemetryRecord } from "@/stores/telemetry";
import TraceCharts from "./TraceCharts.vue";

const { record, root } = defineProps<{ record: TelemetryRecord; root: TelemetryRecord }>();
const open = defineModel<boolean>({ required: true });
const mode = shallowRef("waterfall");
const modes = [
  { label: "性能瀑布图", value: "waterfall" },
  { label: "火焰图", value: "flame" },
  { label: "追踪图", value: "trace" },
];
const recordCount = computed(() => flattenRecords([root]).length);
</script>

<template>
  <Drawer
    v-model:open="open"
    title="追踪详情"
    size="clamp(740px, 50vw, 1200px)"
    :styles="{ wrapper: { maxWidth: '100vw' } }"
    destroy-on-hidden
  >
    <div class="record-heading">
      <span class="kind" :class="record.type">{{ record.type }}</span>
      <h2 class="mono">{{ record.operation }}</h2>
    </div>
    <p class="record-meta mono">
      {{ formatTime(record.timestamp)
      }}<span v-if="record.duration !== undefined">{{ record.duration }} ms</span
      >{{ record.target }}
    </p>
    <dl class="identifiers">
      <div>
        <dt>Trace ID</dt>
        <dd class="mono">{{ record.traceId }}</dd>
      </div>
      <div>
        <dt>记录 ID</dt>
        <dd class="mono">{{ record.id }}</dd>
      </div>
      <div v-if="record.parentId">
        <dt>父 Span ID</dt>
        <dd class="mono">{{ record.parentId }}</dd>
      </div>
    </dl>
    <section class="visualizations" aria-labelledby="visualizations-title">
      <div class="section-heading">
        <Route :size="17" />
        <h3 id="visualizations-title">调用链</h3>
        <span>{{ recordCount }} 条记录</span>
      </div>
      <Segmented
        v-if="root.type === 'span'"
        v-model:value="mode"
        :options="modes"
        aria-label="调用链视图"
      />
      <div class="chart-area">
        <TraceCharts :root="root" :selected-id="record.id" :mode="mode" />
      </div>
    </section>
    <section aria-labelledby="record-attributes-title">
      <h3 id="record-attributes-title">记录属性</h3>
      <dl class="attributes">
        <div v-for="(value, name) in record.attributes" :key="name">
          <dt class="mono">{{ name }}</dt>
          <dd class="mono">{{ value }}</dd>
        </div>
      </dl>
    </section>
  </Drawer>
</template>

<style scoped>
.record-heading {
  display: flex;
  align-items: center;
  gap: 10px;
}
h2 {
  margin: 0;
  font-size: 19px;
  overflow-wrap: anywhere;
}
.record-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  color: var(--muted);
  font-size: 12px;
  margin: 8px 0 16px;
}
.identifiers,
.attributes {
  margin: 0;
  border: 1px solid var(--line);
  border-radius: 8px;
  overflow: hidden;
}
.identifiers div,
.attributes div {
  display: grid;
  grid-template-columns: minmax(82px, 30%) minmax(0, 1fr);
  gap: 9px;
  padding: 8px 10px;
  font-size: 12px;
}
.identifiers div + div,
.attributes div + div {
  border-top: 1px solid var(--line);
}
dt {
  color: var(--muted);
  overflow-wrap: anywhere;
}
dd {
  margin: 0;
  overflow-wrap: anywhere;
}
.visualizations {
  margin: 23px 0;
}
.section-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  color: #355f8a;
}
.section-heading span {
  margin-left: auto;
  color: var(--muted);
  font-size: 12px;
}
h3 {
  font-size: 15px;
  margin: 0 0 8px;
  color: var(--ink);
}
.section-heading h3 {
  margin: 0;
}
.chart-area {
  margin-top: 10px;
}
</style>
