<template>
  <div class="hud-strip" aria-label="Benches, machines and notices" data-testid="hud-strip">
    <button v-for="(slot, index) in store.workshop?.slots ?? []" :key="slot.slot_id" type="button" class="hud-strip__dot" :aria-current="index === bench_index"
      :aria-label="`Go to ${slot.label}`" :title="slot.label" :data-testid="`hud-dot-${index}`" @click="emit('go', index)" />
    <Button v-for="machine in powered" :key="machine.item_id" size="small" outlined :label="`${machine.name}: on`" title="Go to this machine" data-testid="hud-machine" @click="emit('locate', machine.item_id)" />
    <span role="status" data-testid="hud-notice" :data-notice-count="announced">{{ notice }}</span>
    <Button size="small" text aria-label="Inventory" title="Inventory (I)" data-testid="hud-inventory" @click="emit('inventory')"><IconPackages :size="16" /></Button>
    <Button size="small" text aria-label="Save a photo" title="Save a photo of the workshop" data-testid="hud-photo" @click="emit('photo')"><IconCamera :size="16" /></Button>
  </div>
</template>

<script setup lang="ts">
// External
import { IconCamera, IconPackages } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, ref, watch } from 'vue';

// Ours
import { use_workshop_store } from '../../stores/workshop';

/** Inputs. */
interface Props {
    /** The bench in view. */
    bench_index: number;
}
defineProps<Props>();
const emit = defineEmits<{ go: [index: number]; locate: [item_id: string]; inventory: []; photo: [] }>();

const store = use_workshop_store();
const powered = computed(() => store.items.filter(item => item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind));
const parcels = computed(() => store.items.filter(item => item.kind === 'parcel' && item.location !== 'trash').length);
const notice = ref('');
/** How many announcements have been shown, so a repeated message is still a new one. */
const announced = ref(0);
watch(parcels, (now, before) => {
    notice.value = now > before ? 'A parcel has arrived.' : '';
});
watch(() => store.announcement, message => { if (message !== null) { notice.value = message.text; announced.value += 1; } });
</script>

<style scoped>
.hud-strip { position: absolute; right: 0.75rem; bottom: 0.75rem; display: flex; align-items: center; gap: 0.5rem; z-index: 2; }
.hud-strip__dot { width: 0.75rem; height: 0.75rem; padding: 0; border-radius: 50%; border: 1px solid var(--p-primary-color); background: transparent; cursor: pointer; }
.hud-strip__dot[aria-current='true'] { background: var(--p-primary-color); }
</style>
