<template>
  <details v-if="cameras.length > 0 || error !== null" class="camera-panel" @toggle="set_open">
    <summary><IconCamera :size="16" /> Cameras <span v-if="cameras.length">{{ cameras.length }}</span></summary>
    <div v-if="is_open" class="camera-panel__body">
      <p v-if="error !== null" role="status">{{ error }}</p>
      <template v-if="camera !== null">
        <label>
          Camera
          <select v-model="selected">
            <option v-for="item in cameras" :key="item.id" :value="item.id">
              {{ item.name || item.id }}
            </option>
          </select>
        </label>
        <button type="button" class="camera-panel__button" @click="toggle_preview">
          {{ is_previewing ? 'Stop preview' : 'Start preview' }}
        </button>
        <img
          v-if="is_previewing && is_visible" :key="preview_url" :src="preview_url"
          :alt="`Live render from ${camera.name || camera.id}`" @error="on_image_error"
        >
        <div class="camera-panel__actions">
          <a :href="png_url" :download="`${camera.id}.png`">Download PNG</a>
          <button type="button" class="camera-panel__button" @click="void copy_command()">Copy curl command</button>
          <button type="button" class="camera-panel__button" @click="void request_info()">Camera info</button>
        </div>
        <p v-if="message !== null" role="status">{{ message }}</p>
        <div v-if="info !== null" class="camera-panel__info">
          <p>{{ info.size[0] }} × {{ info.size[1] }} pixels · {{ info.near_mm }}–{{ info.far_mm }} mm</p>
          <p>Projection matrix</p>
          <pre>{{ info.K.map(row => row.map(value => value.toFixed(2)).join('  ')).join('\n') }}</pre>
          <p>World from camera (metres)</p>
          <pre>{{ info.T_world_camera.map(row => row.map(value => value.toFixed(4)).join('  ')).join('\n') }}</pre>
        </div>
      </template>
    </div>
  </details>
</template>

<script setup lang="ts">
// External
import { IconCamera } from '@tabler/icons-vue';
import { computed, inject, onMounted, onUnmounted, ref, watch } from 'vue';

// Ours
import type { CameraDefinition } from '@shared-types/generated';
import { CameraService } from '../services/CameraService';
import type { CameraInfo } from '../services/CameraService';
import { use_services } from '../services';
import { use_view_preferences } from '../stores/ui_preferences';
import { desktop_surface } from '../workshop/desktop_surface';

const props = defineProps<{ machine_id: string }>();
const service = new CameraService(use_services().api);
const preferences = use_view_preferences();
const cameras = ref<CameraDefinition[]>([]);
const error = ref<string | null>(null);
const selected = ref('');
const info = ref<CameraInfo | null>(null);
const message = ref<string | null>(null);
const is_open = ref(false);
const is_previewing = ref(false);
const is_page_visible = ref(!document.hidden);
const surface = inject(desktop_surface, null);
/** A picture nobody can see is not streamed: a hidden tab, or a minimised or covered laptop window. */
const is_visible = computed(() => is_page_visible.value && surface?.is_hidden.value !== true);
const camera = computed(() => cameras.value.find(item => item.id === selected.value) ?? cameras.value[0] ?? null);
const preview_url = computed(() => image_url('preview'));
const png_url = computed(() => image_url('png'));
let info_request: AbortController | null = null;

/** Resolve links through the configured API prefix. */
function image_url(output: 'preview' | 'png'): string {
    return camera.value === null ? '' : service.image_url({
        machine_id: props.machine_id, camera_id: camera.value.id, output,
        fps: preferences.value.camera_refresh_fps,
    });
}

/** Release a hidden MJPEG stream and clear transient state on collapse. */
function set_open(event: Event): void {
    if (!(event.currentTarget instanceof HTMLDetailsElement)) return;
    is_open.value = event.currentTarget.open;
    if (!is_open.value) is_previewing.value = false;
}

/** Start the stream only when the user requests it. */
function toggle_preview(): void {
    is_previewing.value = !is_previewing.value;
    message.value = null;
}

/** A broken image means the stream is currently offline. */
function on_image_error(): void {
    message.value = 'Camera preview is unavailable.';
    is_previewing.value = false;
}

/** Hide the image when the tab is backgrounded so the browser closes its stream. */
function update_visibility(): void {
    is_page_visible.value = !document.hidden;
}

/** Copy a request the user can run from a shell. */
async function copy_command(): Promise<void> {
    try {
        const url = new URL(png_url.value, window.location.href).href;
        await navigator.clipboard.writeText(`curl --fail '${url}' -o camera.png`);
        message.value = 'Copied the curl command.';
    } catch {
        message.value = 'Clipboard access is unavailable.';
    }
}

/** Show calibration from the current snapshot. */
async function request_info(): Promise<void> {
    const current = camera.value;
    if (current === null) return;
    info_request?.abort();
    const controller = new AbortController();
    info_request = controller;
    const result = await service.info({
        machine_id: props.machine_id, camera_id: current.id, signal: controller.signal,
    });
    if (controller.signal.aborted) return;
    if (result.is_ok) {
        info.value = result.value;
        message.value = null;
    } else {
        message.value = result.error.message;
    }
}

watch(() => props.machine_id, (machine_id, _previous, on_cleanup) => {
    const controller = new AbortController();
    on_cleanup(() => controller.abort());
    cameras.value = [];
    selected.value = '';
    error.value = null;
    is_previewing.value = false;
    void service.list(machine_id, controller.signal).then(result => {
        if (controller.signal.aborted) return;
        if (result.is_ok) {
            cameras.value = result.value.filter(camera => camera.enabled);
            selected.value = cameras.value[0]?.id ?? '';
        } else {
            error.value = result.error.message;
        }
    }).catch(() => {
        if (!controller.signal.aborted) error.value = 'Cannot load cameras.';
    });
}, { immediate: true });

watch(() => camera.value?.id, () => {
    info_request?.abort();
    info.value = null;
    message.value = null;
});

onMounted(() => document.addEventListener('visibilitychange', update_visibility));
onUnmounted(() => {
    document.removeEventListener('visibilitychange', update_visibility);
    info_request?.abort();
});
</script>

<style scoped>
.camera-panel { border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.65rem; }
.camera-panel summary { cursor: pointer; font-weight: 600; }
.camera-panel summary svg { vertical-align: text-bottom; margin-inline-end: 0.2rem; }
.camera-panel summary span { color: var(--p-text-muted-color); margin-inline-start: 0.35rem; }
.camera-panel__body { display: grid; gap: 0.6rem; padding-top: 0.6rem; }
.camera-panel__body select { max-width: 100%; margin-inline-start: 0.4rem; }
.camera-panel img { width: 100%; height: auto; border-radius: 4px; background: var(--p-content-background); }
.camera-panel__actions { display: flex; flex-wrap: wrap; align-items: center; gap: 0.55rem; }
.camera-panel__button { color: inherit; background: transparent; padding: 0.3rem 0.55rem; border: 1px solid var(--p-content-border-color); border-radius: 4px; cursor: pointer; }
.camera-panel__info { min-width: 0; overflow: auto; }
.camera-panel__info p { margin: 0.25rem 0; }
.camera-panel__info pre { font-size: 0.75rem; }
</style>
