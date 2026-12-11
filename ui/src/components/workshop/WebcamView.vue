<template>
  <div class="webcam" data-testid="webcam-view">
    <p v-if="note" role="status" data-testid="webcam-note">{{ note }}</p>
    <figure v-if="source">
      <img :src="source" :alt="`Camera view of ${machine_name}`" data-testid="webcam-image" @error="note = 'The picture could not be rendered. The bench may be running without its renderer; otherwise try again.'" />
      <figcaption>{{ machine_name }}: a rendered view of the simulated machine, not a real camera.</figcaption>
    </figure>
    <Button size="small" label="Take a new picture" data-testid="webcam-refresh" @click="look" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { onMounted, ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import { use_services } from '../../services';
import { use_workshop_store } from '../../stores/workshop';
import { reached_by } from '../../workshop/stop_all';
import { camera_image_path, first_camera_id } from '../../workshop/webcam';

/** Inputs. */
interface Props {
    /** The webcam on its stand. */
    device: Item;
}
const props = defineProps<Props>();

const services = use_services();
const store = use_workshop_store();
const source = ref('');
const note = ref('');
const machine_name = ref('');

/** Renders what the first camera of the nearest running machine sees now. */
async function look(): Promise<void> {
    const machine = reached_by(store.items, (store.workshop?.slots ?? []).map(slot => slot.slot_id), props.device)[0];
    const machine_id = machine !== undefined && typeof machine.kind !== 'string' && 'machine' in machine.kind ? machine.kind.machine.machine_id : null;
    if (machine === undefined || machine_id === null) { source.value = ''; note.value = 'No switched-on machine in reach. Switch one on, then take a picture.'; return; }
    const camera = await first_camera_id(services.api, machine_id);
    if (camera === null) { source.value = ''; note.value = `${machine.name} has no camera view defined.`; return; }
    machine_name.value = machine.name;
    note.value = '';
    source.value = services.api.url_for(camera_image_path(machine_id, camera, Date.now()));
}

onMounted(look);
</script>

<style scoped>
.webcam { display: grid; gap: 0.35rem; }
.webcam p, .webcam figure { margin: 0; }
.webcam img { width: 100%; height: auto; }
.webcam figcaption { opacity: 0.8; }
</style>
