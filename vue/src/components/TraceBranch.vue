<script setup lang="ts">
import type { TelemetryRecord } from "@/telemetry/sample";

const { node, selectedId } = defineProps<{ node: TelemetryRecord; selectedId: string }>();
</script>

<template>
  <li class="branch">
    <div class="graph-row" :class="{ selected: node.id === selectedId }">
      <span class="kind" :class="node.type">{{ node.type }}</span>
      <strong class="mono">{{ node.operation }}</strong>
      <span v-if="node.duration !== undefined" class="duration mono">{{ node.duration }} ms</span>
    </div>
    <ul v-if="node.children?.length" class="branches">
      <TraceBranch
        v-for="child in node.children"
        :key="child.id"
        :node="child"
        :selected-id="selectedId"
      />
    </ul>
  </li>
</template>

<style scoped>
.branch {
  list-style: none;
}
.branches {
  padding: 0 0 0 18px;
  margin: 0 0 0 13px;
  border-left: 1px solid #a9c1db;
}
.branches > .branch {
  position: relative;
}
.branches > .branch::before {
  content: "";
  position: absolute;
  top: 18px;
  left: -18px;
  width: 16px;
  border-top: 1px solid #a9c1db;
}
.graph-row {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 36px;
  padding: 4px 8px;
  font-size: 12px;
  border-radius: 5px;
}
.graph-row.selected {
  background: #e7f1ff;
}
.graph-row strong {
  overflow-wrap: anywhere;
}
.duration {
  margin-left: auto;
  white-space: nowrap;
  color: var(--muted);
}
@media (max-width: 440px) {
  .branches {
    padding-left: 11px;
    margin-left: 5px;
  }
  .branches > .branch::before {
    left: -11px;
    width: 10px;
  }
}
</style>
