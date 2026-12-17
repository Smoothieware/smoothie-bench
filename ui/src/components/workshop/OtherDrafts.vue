<template>
  <details v-if="rows.length > 0" ref="shelf" class="other-drafts" data-testid="other-drafts" :open="is_open" @toggle="is_open = ($event.target as HTMLDetailsElement).open">
    <summary>Recovered and unsaved programs ({{ rows.length }})</summary>
    <p v-if="!programs.is_storage_ok" role="alert">This browser refuses to keep drafts. Download them before closing the tab.</p>
    <p v-else>These texts are kept in this browser, not on a card.</p>
    <ul>
      <li v-for="row in rows" :key="row.draft.key" :data-testid="`shelf-${row.draft.name}`">
        <span class="other-drafts__name">{{ row.draft.name }}</span>
        <span>{{ row.place }} · {{ local_label(row.draft) }}<template v-if="row.draft.saved_at_ms !== null"> · {{ time(row.draft.saved_at_ms) }}</template></span>
        <span class="other-drafts__row">
          <button type="button" @click="opened = opened === row.draft.key ? null : row.draft.key">{{ opened === row.draft.key ? 'Close' : 'Open' }}</button>
          <button type="button" @click="download_draft(row.draft)">Download {{ row.draft.name }}</button>
          <label>Send to
            <select :aria-label="`Machine for ${row.draft.name}`" :data-testid="`assign-${row.draft.name}`" @change="assign(row.draft, $event)">
              <option value="">Choose a machine…</option>
              <option v-for="place in places" :key="place.board_id" :value="place.board_id">{{ place.label }}</option>
            </select>
          </label>
          <button type="button" :data-testid="`shelf-discard-${row.draft.name}`" @click="discard(row.draft)">{{ doomed === row.draft.key ? 'Really discard?' : 'Discard' }}</button>
        </span>
        <ProgramEditor v-if="opened === row.draft.key" :key="row.draft.key" :draft="row.draft" :busy="false" is_detached start_preview @close="opened = null" />
      </li>
    </ul>
  </details>
  <p v-if="note !== ''" role="status" data-testid="other-drafts-note">{{ note }}</p>
</template>

<script setup lang="ts">
// External
import { computed, nextTick, onMounted, ref, watch } from 'vue';

// Ours
import { UNASSIGNED, use_workshop_programs } from '../../stores/workshop_programs';
import { use_workshop_store } from '../../stores/workshop';
import { bench_label } from '../../workshop/device_link';
import { download_draft } from '../../workshop/download_draft';
import { machines } from '../../workshop/links';
import { is_dirty, local_label } from '../../workshop/program_draft';
import type { ProgramDraft } from '../../workshop/program_draft';
import { reveal } from '../../workshop/reveal';
import ProgramEditor from './ProgramEditor.vue';

/** The shelf of unsaved programs that the board in use does not own. It works with every machine off or gone. */
const props = defineProps<{ active: string | null }>();
const programs = use_workshop_programs();
const workshop = use_workshop_store();
const shelf = ref<HTMLDetailsElement | null>(null);
const is_open = ref(false);
const opened = ref<string | null>(null);
const doomed = ref<string | null>(null);
const note = ref('');

/** The card of every machine in the room. */
const places = computed(() => (workshop.workshop === null ? [] : machines(workshop.workshop)).flatMap(item => {
    const board_id = typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.board_ids[0] : undefined;
    return board_id === undefined ? [] : [{ board_id, label: `${item.name} · ${bench_label(workshop.workshop, item)} · ${item.state.powered ? 'on' : 'off'}` }];
}));
const rows = computed(() => [...programs.cards].flatMap(([id, card]) => (id === props.active ? [] : [...card.drafts.values()].filter(is_dirty).map(draft => ({
    draft, place: id === UNASSIGNED ? 'No machine chosen' : places.value.find(place => place.board_id === id)?.label ?? `Board ${id}, not in the room`,
})))));

/** When a text was kept, on the player's clock. */
function time(at_ms: number): string { return new Date(at_ms).toLocaleString('sv-SE'); }

/** Gives a program a destination. It becomes a local draft there; nothing is written. */
function assign(draft: ProgramDraft, event: Event): void {
    const select = event.target as HTMLSelectElement;
    const place = places.value.find(candidate => candidate.board_id === select.value);
    select.value = '';
    if (place === undefined) return;
    const copy = programs.assign(draft, place.board_id);
    opened.value = null;
    note.value = place.board_id === props.active ? `${copy.name} is open below.` : `${copy.name} waits for ${place.label}. Choose that machine above to save it on the card.`;
}
/** The second press drops the text for good. */
function discard(draft: ProgramDraft): void {
    if (doomed.value !== draft.key) { doomed.value = draft.key; return; }
    doomed.value = null;
    void programs.discard(draft.board_id, draft.key);
}

/** A program that was just dropped without a machine comes into view. */
watch(() => programs.spotlight, async key => {
    if (key === null || !rows.value.some(row => row.draft.key === key)) return;
    programs.spotlight = null;
    is_open.value = true;
    opened.value = key;
    await nextTick();
    reveal(shelf.value, true);
}, { immediate: true });
onMounted(() => { void programs.hydrate(); });
</script>

<style scoped>
.other-drafts { font-size: .9rem; overflow-wrap: anywhere; }
.other-drafts summary { cursor: pointer; font-weight: 600; }
.other-drafts p { margin: .3rem 0; }
.other-drafts ul { list-style: none; padding: 0; margin: .25rem 0 .6rem; display: grid; gap: .5rem; }
.other-drafts li { display: grid; gap: .15rem; min-width: 0; }
.other-drafts__name { font-weight: 600; }
.other-drafts__row { display: flex; flex-wrap: wrap; gap: .2rem .9rem; align-items: center; }
.other-drafts__row select { font: inherit; max-width: 14rem; color: inherit; background: #14161a; border: 1px solid #444a55; border-radius: 4px; padding: .2rem; }
.other-drafts__row button { background: transparent; color: inherit; border: 0; font: inherit; cursor: pointer; text-decoration: underline; padding: .3rem 0; overflow-wrap: anywhere; }
</style>
