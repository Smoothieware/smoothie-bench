<template>
  <div class="builder-camera-preview">
    <button type="button" class="builder-camera-preview__button" :disabled="is_rendering" @click="void render()">
      <IconCamera :size="16" /> {{ is_rendering ? 'Rendering…' : 'Render preview' }}
    </button>
    <a v-if="is_saved" :href="image_url" :download="`${camera.id}.png`">Download camera PNG</a>
    <p v-if="error !== null" role="status">{{ error }}</p>
    <img v-if="preview_url !== null" :src="preview_url" :alt="`Preview of ${camera.name || camera.id}`">
  </div>
</template>

<script setup lang="ts">
// External
import { IconCamera } from '@tabler/icons-vue';
import { computed, onUnmounted, ref, watch } from 'vue';

// Ours
import type { CameraDefinition } from '@shared-types/generated';
import { CameraService } from '../../../services/CameraService';
import { use_services } from '../../../services';

const props = defineProps<{ machine_id: string; camera: CameraDefinition; is_saved: boolean }>();
const service = new CameraService(use_services().api);
const preview_url = ref<string | null>(null);
const error = ref<string | null>(null);
const is_rendering = ref(false);
const image_url = computed(() => service.image_url({
    machine_id: props.machine_id, camera_id: props.camera.id, output: 'png',
}));
let current: AbortController | null = null;

/** Request one image from the running session without saving the draft. */
async function render(): Promise<void> {
    clear();
    const controller = new AbortController();
    current = controller;
    is_rendering.value = true;
    try {
        const result = await service.preview({
            machine_id: props.machine_id, camera: props.camera, signal: controller.signal,
        });
        if (controller.signal.aborted) return;
        if (result.is_ok) {
            preview_url.value = URL.createObjectURL(new Blob([result.value.bytes], { type: 'image/png' }));
        } else {
            error.value = result.error.message;
        }
    } catch {
        if (!controller.signal.aborted) error.value = 'Cannot load the camera preview.';
    } finally {
        if (!controller.signal.aborted) is_rendering.value = false;
    }
}

/** Cancel a superseded request and release its image URL. */
function clear(): void {
    current?.abort();
    if (preview_url.value !== null) URL.revokeObjectURL(preview_url.value);
    preview_url.value = null;
    error.value = null;
    is_rendering.value = false;
}

watch(() => [props.machine_id, props.camera], clear, { deep: true });
onUnmounted(clear);
</script>

<style scoped>
.builder-camera-preview { display: flex; flex-wrap: wrap; align-items: center; gap: 0.6rem; padding-block: 0.5rem; }
.builder-camera-preview__button { color: inherit; background: transparent; padding: 0.3rem 0.55rem; border: 1px solid var(--p-content-border-color); border-radius: 4px; cursor: pointer; display: inline-flex; gap: 0.4rem; align-items: center; }
.builder-camera-preview__button:disabled { cursor: wait; }
.builder-camera-preview img { width: min(100%, 48rem); height: auto; border-radius: 4px; }
.builder-camera-preview p { width: 100%; margin: 0; }
</style>
