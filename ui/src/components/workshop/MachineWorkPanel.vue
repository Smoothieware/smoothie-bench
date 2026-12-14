<template>
  <section class="work" aria-label="On this machine" data-testid="machine-work">
    <strong>On this machine</strong>
    <p v-if="contents.length === 0" class="work__hint">Nothing yet. Select stock, a vise or a tool and use "Put on a machine".</p>
    <ul v-else class="work__list">
      <li v-for="entry in contents" :key="entry.item_id" :data-testid="`work-${entry.item_id}`">
        <span>{{ entry.name }} <small>({{ entry.place }})</small></span>
        <small v-if="entry.is_stock && (entry.hold === 'clamped' || entry.hold === 'vised') && !entry.is_tight" class="work__loose" :data-testid="`untightened-${entry.item_id}`">Not tightened: turn the knob or screw with the wrench.</small>
        <small v-if="entry.is_stock && needs_hold && entry.hold === 'resting'" class="work__loose" :data-testid="`loose-${entry.item_id}`">Loose: clamp, glue or tape it with the tools in the machine view before cutting.</small>
        <small v-if="entry.is_stock" :data-testid="`holding-${entry.item_id}`">Holding: {{ entry.hold }}</small>
        <div v-if="entry.is_stock && can_check" class="work__place" role="group" :aria-label="`Adjust ${entry.name} on the table. Arrows shift 1 mm, Shift 0.1 mm, Control 10 mm; R turns 15 degrees.`" title="Arrows shift 1 mm, Shift 0.1, Ctrl 10; R turns 15 degrees" @keydown="place_by_key(entry.item_id, $event)">
          <Button v-for="nudge in NUDGES" :key="nudge.label" size="small" severity="secondary" :label="nudge.label" :aria-label="`${nudge.name} ${entry.name}`" :data-testid="`place-${nudge.id}-${entry.item_id}`" @click="emit('place', entry.item_id, nudge.step)" />
        </div>
        <PlacementNumbers v-if="entry.is_stock && can_check" :item_id="entry.item_id" :name="entry.name" :placed="entry.placed ?? null" @place="step => emit('place', entry.item_id, step)" />
        <Button size="small" text label="Take off" :aria-label="`Take ${entry.name} off`" :data-testid="`takeoff-${entry.item_id}`" @click="emit('take_off', entry.item_id)" />
      </li>
    </ul>
    <p v-for="entry in contents.filter(entry => entry.place === 'in the tool holder' && needs_hold && !entry.is_tight)" :key="`tight-${entry.item_id}`" class="work__hint">The collet nut is loose: tighten it with the wrench before starting the spindle.</p>
    <Button v-if="is_plotter && can_check" size="small" severity="secondary" label="Save the drawing (PNG)" data-testid="save-drawing" @click="emit('save_drawing')" />
    <Button v-if="can_check" size="small" text label="Save shape (STL)" data-testid="save-shape" @click="emit('save_shape')" />
    <p v-if="height !== null" class="work__hint" role="status" data-testid="height-reading">{{ height }} <small>(from the simulator's exact model)</small></p>
    <p v-if="note !== null" class="work__note" role="status" data-testid="work-note">{{ note }}</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import PlacementNumbers from './PlacementNumbers.vue';
import { step_of_key } from '../../workshop/placement';
import type { PlacementStep } from '../../workshop/placement';
import type { Item } from '@shared-types/generated';

const NUDGES: ReadonlyArray<{ id: string; label: string; name: string; step: PlacementStep }> = [
    { id: 'x-minus', label: 'X-', name: 'Shift left 10 mm:', step: { kind: 'shift', x_mm: -10, y_mm: 0 } },
    { id: 'x-plus', label: 'X+', name: 'Shift right 10 mm:', step: { kind: 'shift', x_mm: 10, y_mm: 0 } },
    { id: 'y-minus', label: 'Y-', name: 'Shift 10 mm towards minus Y:', step: { kind: 'shift', x_mm: 0, y_mm: -10 } },
    { id: 'y-plus', label: 'Y+', name: 'Shift 10 mm towards plus Y:', step: { kind: 'shift', x_mm: 0, y_mm: 10 } },
    { id: 'turn', label: 'Turn 90', name: 'Turn a quarter:', step: { kind: 'turn', deg: 90 } },
];

/** One thing fitted to the machine. */
export interface WorkEntry { item_id: string; name: string; place: string; is_stock: boolean; hold: string; is_tight?: boolean; placed?: Item['state']['table_placement'] }

/** Inputs. */
interface Props {
    /** Stock, workholding and tools on the machine. */
    contents: readonly WorkEntry[];
    /** Why the simulator workpiece differs from the item, if it does. */
    note?: string | null;
    /** A printer offers to take its print off. */
    is_printer?: boolean;
    /** A plotter offers to save what it drew. */
    is_plotter?: boolean;
    /** Whether the machine is running, so its tool height can be read. */
    can_check?: boolean;
    /** Whether this machine's cutter can move a part that only rests. */
    needs_hold?: boolean;
    /** The last tool height reading. */
    height?: string | null;
}
withDefaults(defineProps<Props>(), { note: null, can_check: false, height: null, needs_hold: false });
const emit = defineEmits<{ take_off: [item_id: string]; save_shape: []; place: [item_id: string, step: PlacementStep]; save_drawing: [] }>();

function place_by_key(item_id: string, event: KeyboardEvent): void {
    const step = step_of_key(event);
    if (step === null) return;
    event.preventDefault();
    event.stopPropagation();
    emit('place', item_id, step);
}
</script>

<style scoped>
.work__loose { color: var(--p-amber-500); }
.work { display: grid; gap: 0.4rem; border-top: 1px solid #444a55; padding-top: 0.5rem; }
.work__list { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.4rem; }
.work__list li { display: grid; gap: 0.2rem; }
.work__place { display: flex; flex-wrap: wrap; gap: 0.25rem; }
.work__hint, .work__note { margin: 0; font-size: 0.8rem; opacity: 0.75; }
.work__note { color: #f0b429; opacity: 1; }
</style>
