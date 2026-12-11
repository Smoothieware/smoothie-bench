<template>
  <div v-if="error !== null" class="boundary" role="alert" data-testid="error-boundary">
    <IconBug :size="16" /> {{ label }} failed: {{ error }}
    <Button size="small" text @click="retry"><IconRefresh :size="14" /> Retry</Button>
  </div>
  <slot v-else />
</template>

<script setup lang="ts">
// External
import { IconBug, IconRefresh } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { inject, onErrorCaptured, ref } from 'vue';

// Ours
import { diagnostics_key } from '../services/diagnostics_service';

/** Inputs. */
interface Props {
    /** Name of the region, shown in the fallback. */
    label: string;
}

const props = defineProps<Props>();
const diagnostics = inject(diagnostics_key, null);
const error = ref<string | null>(null);

/** Shows the region again. */
function retry(): void {
    error.value = null;
}

onErrorCaptured((captured: unknown) => {
    const location = `ErrorBoundary.vue:onErrorCaptured (${props.label})`;
    if (diagnostics === null) console.error(`Error in ${location}`, captured);
    else diagnostics.error(location, captured);
    error.value = captured instanceof Error ? captured.message : String(captured);
    return false;
});
</script>

<style scoped>
.boundary { display: flex; align-items: center; gap: 0.4rem; padding: 0.5rem; color: #ffb4a8; background: #2a1d1d; border: 1px solid #5c3030; font-size: 0.85rem; }
</style>
