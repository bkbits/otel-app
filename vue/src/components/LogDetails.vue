<script setup lang="ts">
import { computed } from "vue";
import { Drawer } from "antdv-next";
import { formatDateTime } from "@/telemetry/format";
import type { LogDto } from "@/api/types";

const { log } = defineProps<{ log: LogDto }>();
const open = defineModel<boolean>({ required: true });

const severityText = computed(() => {
  if (log.severity === "UNSPECIFIED") return "UNSPECIFIED";
  if (!log.severityText || log.severityText.toUpperCase() === log.severity) return log.severity;
  return `${log.severity} (${log.severityText})`;
});
const attributeEntries = computed(() =>
  Object.entries(log.attributes ?? {}).sort(([a], [b]) => a.localeCompare(b)),
);
</script>

<template>
  <Drawer
    v-model:open="open"
    title="日志详情"
    size="clamp(560px, 44vw, 1000px)"
    :styles="{ wrapper: { maxWidth: '100vw' } }"
    destroy-on-hidden
  >
    <div class="log-heading">
      <span class="severity" :class="log.severity.toLowerCase()">{{
        log.severity === "UNSPECIFIED" ? "—" : log.severity
      }}</span>
      <h2 class="mono">{{ log.scope || log.service }}</h2>
    </div>
    <p class="log-meta mono">
      <span>{{ formatDateTime(log.timestamp) }}</span>
      <span>{{ log.service }}</span>
      <span>{{ severityText }} · {{ log.severityNumber }}</span>
    </p>
    <section aria-labelledby="log-body-title">
      <h3 id="log-body-title">日志内容</h3>
      <pre class="log-body">{{ log.body || "—" }}</pre>
    </section>
    <dl class="identifiers">
      <div>
        <dt>Trace ID</dt>
        <dd class="mono">{{ log.traceId || "—" }}</dd>
      </div>
      <div v-if="log.spanId">
        <dt>Span ID</dt>
        <dd class="mono">{{ log.spanId }}</dd>
      </div>
      <div>
        <dt>观测时间</dt>
        <dd class="mono">{{ formatDateTime(log.observedTimestamp) }}</dd>
      </div>
      <div v-if="log.scope">
        <dt>Scope</dt>
        <dd class="mono">{{ log.scope }}</dd>
      </div>
    </dl>
    <section aria-labelledby="log-attributes-title">
      <h3 id="log-attributes-title">日志属性</h3>
      <dl v-if="attributeEntries.length" class="attributes">
        <div v-for="[name, value] in attributeEntries" :key="name">
          <dt class="mono">{{ name }}</dt>
          <dd class="mono">{{ value }}</dd>
        </div>
      </dl>
      <p v-else class="no-attributes">无属性</p>
    </section>
  </Drawer>
</template>

<style scoped>
.log-heading {
  display: flex;
  align-items: center;
  gap: 10px;
}
h2 {
  margin: 0;
  font-size: 17px;
  overflow-wrap: anywhere;
}
.severity {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 56px;
  padding: 2px 8px;
  border-radius: 5px;
  font-family: var(--mono);
  font-size: 12px;
  font-weight: 600;
  color: #4a6078;
  background: #eef3f8;
  flex: none;
}
.severity.trace {
  color: #5c6b7c;
  background: #f0f3f7;
}
.severity.debug {
  color: #3f5f93;
  background: #eaf1fc;
}
.severity.info {
  color: #126369;
  background: #e6f5f4;
}
.severity.warn {
  color: #8a5a10;
  background: #fdf3e2;
}
.severity.error {
  color: #a83b2b;
  background: #fdecea;
}
.severity.fatal {
  color: #fff;
  background: #b02a37;
}
.severity.unspecified {
  color: #6b7b8c;
  background: #f2f5f8;
}
.log-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  color: var(--muted);
  font-size: 12px;
  margin: 8px 0 16px;
}
h3 {
  font-size: 15px;
  margin: 0 0 8px;
  color: var(--ink);
}
.log-body {
  margin: 0 0 18px;
  padding: 10px 12px;
  max-height: 300px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: #f8fafc;
  color: #22384f;
  font-family: var(--mono);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.identifiers,
.attributes {
  margin: 0 0 18px;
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
.no-attributes {
  margin: 0;
  color: var(--muted);
  font-size: 12px;
}
</style>
