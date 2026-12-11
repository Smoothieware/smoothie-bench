<template>
  <div v-if="count > 1" class="group-bar" role="toolbar" aria-label="Selected items" data-testid="group-bar">
    <span>{{ count }} items selected</span>
    <Button size="small" label="Put away" data-testid="group-put-away" @click="emit('put_away')" />
    <Button size="small" severity="danger" label="Move to trash" data-testid="group-delete" @click="emit('remove')" />
    <Button size="small" text label="Clear" data-testid="group-clear" @click="emit('clear')" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

/** Inputs. */
interface Props {
    /** How many items are selected together. */
    count: number;
}
defineProps<Props>();
const emit = defineEmits<{ put_away: []; remove: []; clear: [] }>();
</script>

<style scoped>
.group-bar { position: absolute; left: 50%; bottom: 3rem; transform: translateX(-50%); display: flex; align-items: center; gap: 0.5rem; padding: 0.4rem 0.75rem; z-index: 3; background: var(--p-content-background); border: 1px solid var(--p-content-border-color); border-radius: 0.5rem; }
</style>
