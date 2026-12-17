<template>
  <div v-if="finding.text !== ''" class="link" :data-kind="finding.kind">
    <p :role="finding.kind === 'opening' || finding.kind === 'lost' ? undefined : 'status'" :data-testid="finding.kind === 'held' ? 'control-held' : 'control-trouble'">{{ finding.text }}</p>
    <!-- The sentence above counts seconds; a screen reader hears only what happened. -->
    <span v-if="finding.kind === 'opening' || finding.kind === 'lost'" class="link__spoken" role="status">{{ finding.kind === 'opening' ? 'Connecting to the board' : link.error }}</span>
    <Button v-if="finding.kind === 'lost' || (finding.kind === 'opening' && link.error !== '')" size="small" severity="secondary" :label="link.retry_at_ms === null ? 'Reconnect' : 'Retry now'" data-testid="control-reconnect" @click="emit('retry')" />
    <Button v-if="finding.kind === 'no_board'" size="small" severity="secondary" label="Find board again" data-testid="control-find" @click="emit('refresh')" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, ref } from 'vue';

// Ours
import { diagnose_link } from '../../workshop/link_diagnosis';
import type { LinkEvidence, TargetEvidence } from '../../workshop/link_diagnosis';

/** Why the laptop does or does not control its machine, with the one action that helps. */
const props = defineProps<{ link: LinkEvidence; target: TargetEvidence }>();
const emit = defineEmits<{ retry: []; refresh: [] }>();
const now_ms = ref(Date.now());
const clock = setInterval(() => { now_ms.value = Date.now(); }, 1000);
onBeforeUnmount(() => clearInterval(clock));
const finding = computed(() => diagnose_link(props.link, props.target, Math.max(now_ms.value, props.link.attempt_at_ms ?? 0)));
</script>

<style scoped>
.link { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: center; border-left: 4px solid #f2a541; padding-left: 0.6rem; }
.link[data-kind=opening], .link[data-kind=silent] { border-color: #64b5f6; }
.link[data-kind=lost], .link[data-kind=alarm] { border-color: #ffbc9b; }
.link p { margin: 0; flex: 1 1 16rem; overflow-wrap: anywhere; }
.link__spoken { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
