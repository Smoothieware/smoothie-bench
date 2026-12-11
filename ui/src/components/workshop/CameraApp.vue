<template>
  <section class="camera-app" data-testid="camera-app">
    <p v-if="machines.length === 0" role="status">No machine in the workshop yet. Order one in the shop and unpack it.</p>
    <template v-else>
      <label>
        Machine
        <select v-model="chosen" data-testid="camera-app-machine">
          <option v-for="machine in machines" :key="machine.machine_id" :value="machine.machine_id">{{ machine.name }}</option>
        </select>
      </label>
      <ErrorBoundary :key="chosen" label="Cameras">
        <CameraPanel :machine_id="chosen" />
      </ErrorBoundary>
      <p class="camera-app__hint">Only machines whose definition declares a camera show pictures; they need the machine switched on and the bench renderer running.</p>
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, ref, watch } from 'vue';

// Ours
import CameraPanel from '../CameraPanel.vue';
import ErrorBoundary from '../ErrorBoundary.vue';
import type { Item } from '@shared-types/generated';

/** Inputs. */
interface Props { items: readonly Item[] }
const props = defineProps<Props>();
const machines = computed(() => props.items.flatMap(item => typeof item.kind !== 'string' && 'machine' in item.kind && item.kind.machine.machine_id !== null
    ? [{ machine_id: item.kind.machine.machine_id, name: item.name }] : []));
const chosen = ref('');
watch(machines, list => { if (!list.some(machine => machine.machine_id === chosen.value)) chosen.value = list[0]?.machine_id ?? ''; }, { immediate: true });
</script>

<style scoped>
.camera-app { display: flex; flex-direction: column; gap: 0.75rem; padding: 1rem; overflow: auto; }
.camera-app :deep(img) { max-height: 52vh; max-width: 100%; object-fit: contain; }
.camera-app__hint { opacity: 0.7; font-size: 0.85rem; }
</style>
