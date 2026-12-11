<template>
  <section class="image" data-testid="sd-image-card">
    <h3>Card backing</h3>
    <p v-if="info === null && message === null">Reading the card…</p>
    <template v-if="info">
      <p data-testid="sd-backing">{{ info.backing.kind === 'image' ? `FAT32 image, ${info.backing.size_mib} MiB` : 'Folder on this computer' }}</p>
      <p v-if="info.free_bytes_estimate !== null">About {{ Math.round(info.free_bytes_estimate / 1048576) }} MiB free.</p>
      <p v-if="info.last_writeback_at">Image last written {{ info.last_writeback_at.replace('T', ' ').replace('Z', ' UTC') }}.</p>
      <p v-if="info.is_recovery_pending">A newer working copy will be recovered at the next start.</p>
      <p v-if="is_running">Stop the board to convert, attach or extract an image.</p>
      <div class="image__bar">
        <label>Size, MiB <input v-model.number="size_mib" type="number" min="64" max="4096" class="p-inputtext" data-testid="sd-image-size"></label>
        <Button size="small" outlined :disabled="is_blocked" data-testid="sd-image-create"
          :label="info.backing.kind === 'image' ? 'Make a new image' : 'Convert to image'" @click="void create()" />
        <label>Attach an image <input type="file" accept=".img" :disabled="is_blocked" data-testid="sd-image-attach" @change="on_attach"></label>
        <template v-if="info.backing.kind === 'image'">
          <Button size="small" outlined label="Back to folder" :disabled="is_blocked" data-testid="sd-image-extract" @click="void extract()" />
          <a :href="services.sd_cards.image_url(board_id)" download data-testid="sd-image-download">Download image</a>
        </template>
      </div>
      <p v-if="job" aria-live="polite">{{ job }}</p>
    </template>
    <p v-if="message" role="alert" data-testid="sd-image-message">{{ message }}</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import type { JobView, SdImageInfo } from '@shared-types/generated';

// Ours
import { use_services } from '../../services';
import type { ServiceResult } from '../../services/result';

/** Whether the card is a folder or an image, and the changes between the two. */
const props = defineProps<{ board_id: string; is_running: boolean }>();
const emit = defineEmits<{ changed: [] }>();
const services = use_services();
const info = shallowRef<SdImageInfo | null>(null);
const message = ref<string | null>(null);
const job = ref<string | null>(null);
const size_mib = ref(256);
const is_blocked = computed(() => props.is_running || job.value !== null);
let is_alive = true;

/** Reads the backing again. */
async function load(): Promise<void> {
    const result = await services.sd_cards.image_info(props.board_id);
    if (result.is_ok) info.value = result.value;
    else message.value = result.error.message;
}

/** Waits for a conversion job, then shows what it did. */
async function follow(started: ServiceResult<JobView>): Promise<void> {
    message.value = null;
    if (!started.is_ok) {
        message.value = started.error.message;
        job.value = null;
        return;
    }
    let view = started.value;
    while (view.state === 'running' && is_alive) {
        job.value = `${view.message || 'Working'} (${Math.round(view.progress * 100)} %)`;
        await new Promise(resolve => setTimeout(resolve, 500));
        const next = await services.sd_cards.job(view.job_id);
        if (!next.is_ok) break;
        view = next.value;
    }
    job.value = null;
    if (view.state === 'failed') message.value = view.message;
    await load();
    emit('changed');
}

/** Converts the folder, or makes a fresh image. */
async function create(): Promise<void> {
    job.value = 'Starting';
    await follow(await services.sd_cards.image_create(props.board_id, size_mib.value));
}

/** Writes the image back into the folder and uses the folder again. */
async function extract(): Promise<void> {
    job.value = 'Starting';
    await follow(await services.sd_cards.image_extract(props.board_id));
}

/** Replaces the card with an uploaded image. */
async function on_attach(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    job.value = `Uploading ${file.name}`;
    const result = await services.sd_cards.image_attach(props.board_id, file);
    job.value = null;
    message.value = result.is_ok ? null : result.error.message;
    if (result.is_ok) info.value = result.value;
    emit('changed');
}

onMounted(() => void load());
onBeforeUnmount(() => { is_alive = false; });
</script>

<style scoped>
.image__bar { display: flex; flex-wrap: wrap; gap: 1rem; align-items: center; }
.image__bar input[type='number'] { width: 6rem; }
a { color: var(--p-primary-color); }
</style>
