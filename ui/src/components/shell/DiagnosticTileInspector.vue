<template>
  <details v-if="session.session !== null && workpiece.summary !== null" @toggle="on_toggle">
    <summary>Inspect stock intervals</summary>
    <form class="tile-inspector" @submit.prevent="void inspect()">
      <label>Tile ID <input v-model.trim="tile_id" list="diagnostic-tiles" required></label>
      <datalist id="diagnostic-tiles">
        <option v-for="tile in tiles" :key="tile" :value="tile" />
      </datalist>
      <label>Ray U <input v-model.number="u" type="number" min="0" required></label>
      <label>Ray V <input v-model.number="v" type="number" min="0" required></label>
      <button type="submit" :disabled="is_loading">Read intervals</button>
    </form>
    <p v-if="message" role="status">{{ message }}</p>
    <template v-if="ray">
      <p>Epoch {{ ray.epoch }} · Version {{ ray.version }} · Pitch {{ ray.pitch_mm }} mm · Axis origin {{ ray.axis_origin_mm }} mm</p>
      <p v-if="!ray.is_present">This ray is outside the lattice.</p>
      <p v-else-if="ray.intervals.length === 0">This ray has no material intervals.</p>
      <table v-else>
        <caption>Intervals measured from the axis origin</caption>
        <thead><tr><th scope="col">Start (mm)</th><th scope="col">End (mm)</th><th scope="col">Material</th><th scope="col">Tag</th><th scope="col">Flags</th></tr></thead>
        <tbody>
          <tr v-for="(row, index) in ray.intervals.slice(0, 100)" :key="index">
            <td>{{ row.lo_mm }}</td><td>{{ row.hi_mm }}</td><td>{{ row.material }}</td><td>{{ row.tag }}</td><td>{{ row.flags }}</td>
          </tr>
        </tbody>
      </table>
      <p v-if="ray.intervals.length > 100">Showing 100 of {{ ray.intervals.length }} intervals.</p>
    </template>
  </details>
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import { inspect_sbtl_ray } from '../../format/sbtl_ray';
import type { SbtlRay } from '../../format/sbtl_ray';
import { use_services } from '../../services';
import { use_session_store } from '../../stores/session';
import { use_workpiece_store } from '../../stores/workpiece';

const services = use_services();
const session = use_session_store();
const workpiece = use_workpiece_store();
const tile_id = ref('');
const u = ref(0);
const v = ref(0);
const ray = shallowRef<SbtlRay | null>(null);
const message = ref('');
const tiles = shallowRef<readonly string[]>([]);
const is_loading = ref(false);
let request: AbortController | null = null;
let tile_list_request: AbortController | null = null;

/** Drops a pending response when the displayed workpiece changes. */
function clear_inspection(): void {
    request?.abort();
    request = null;
    is_loading.value = false;
    ray.value = null;
    message.value = '';
}

/** Supplies allocated Z tiles as keyboard-selectable values while the inspector is open. */
function on_toggle(event: Event): void {
    tile_list_request?.abort();
    tile_list_request = null;
    if (!(event.currentTarget instanceof HTMLDetailsElement) || !event.currentTarget.open) return;
    const session_id = session.session?.id;
    const workpiece_id = workpiece.summary?.id;
    if (session_id === undefined || workpiece_id === undefined) return;
    const current = new AbortController();
    tile_list_request = current;
    void services.workpieces.list_tiles(session_id, workpiece_id, current.signal).then(result => {
        if (current !== tile_list_request) return;
        tile_list_request = null;
        if (result.is_ok) tiles.value = result.value.items.map(item => item.tile);
        else message.value = result.error.message;
    });
}

/** Reads the selected ray from the current stock and handles invalid or stale input. */
async function inspect(): Promise<void> {
    const session_id = session.session?.id;
    const workpiece_id = workpiece.summary?.id;
    if (session_id === undefined || workpiece_id === undefined) return;
    clear_inspection();
    const current = new AbortController();
    const selected = { u: u.value, v: v.value };
    request = current;
    is_loading.value = true;
    const result = await services.workpieces.get_tile_intervals({ session_id, workpiece_id, tile_id: tile_id.value, signal: current.signal });
    if (current !== request) return;
    request = null;
    is_loading.value = false;
    const inspected = result.is_ok ? inspect_sbtl_ray(result.value.bytes, selected) : result;
    if (inspected.is_ok) ray.value = inspected.value;
    else message.value = inspected.error.message;
}

/** Discards both selections and outstanding requests when their workpiece stops being current. */
function clear_workpiece(): void {
    tile_list_request?.abort();
    tile_list_request = null;
    tile_id.value = '';
    tiles.value = [];
    clear_inspection();
}

watch([() => session.session?.id, () => workpiece.summary?.id], clear_workpiece);
onBeforeUnmount(clear_workpiece);
</script>

<style scoped>
.tile-inspector { display: flex; flex-wrap: wrap; align-items: end; gap: 0.6rem; }
.tile-inspector label { display: grid; gap: 0.2rem; }
.tile-inspector input { inline-size: 7rem; }
table { border-spacing: 0.6rem 0.3rem; text-align: left; }
</style>
