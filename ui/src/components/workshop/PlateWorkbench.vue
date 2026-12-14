<template>
  <div class="desk" role="dialog" aria-label="Name plate workbench" data-testid="plate-workbench" @keydown.esc.stop="emit('close')">
    <canvas ref="stage" class="desk__stage" aria-hidden="true" />
    <p class="desk__hint">Click the plate and type. Take a pen from the mug, press a stencil on the plate, or pull a panel from the pile. Click the dark beyond the desk or press Enter to hang it back, Esc to put it back unchanged.</p>
    <p v-if="hover_text !== null" class="desk__label" data-testid="plate-hover">{{ hover_text }}</p>
    <input ref="field" v-model="text" class="desk__typing" maxlength="28" aria-label="Bench name" data-testid="plate-text" @keydown.enter="commit">
    <div class="desk__bar">
      <Button size="small" label="Hang it back" data-testid="plate-done" @click="commit" />
      <Button size="small" text label="Put it back unchanged" data-testid="plate-cancel" @click="emit('close')" />
    </div>
    <!-- The same things as buttons, for the keyboard and screen readers. -->
    <div class="desk__keys">
      <button v-for="entry in PENS" :key="entry.id" type="button" :aria-label="`Pen: ${entry.name}`" :data-testid="`pen-${entry.id}`" @click="choose('pen', entry.id)" />
      <button v-for="entry in STENCILS" :key="entry.id" type="button" :aria-label="`Stencil: ${entry.name}`" :data-testid="`stencil-${entry.id}`" @click="choose('stencil', entry.id)" />
      <button v-for="entry in pile" :key="entry.id" type="button" :aria-label="`Panel: ${entry.name}`" :data-testid="`pile-${entry.id}`" @click="choose('panel', entry.id)" />
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import { PlateDesk } from '../../three/workshop/plate_desk';
import type { DeskKind, PileEntry } from '../../three/workshop/plate_desk';
import { BLANK_PANELS, DEFAULT_LOOK, PENS, STENCILS, pile_match } from '../../workshop/plate_style';
import type { PlateLook, SavedStyle } from '../../workshop/plate_style';

/** Inputs. */
interface Props {
    /** The bench's name as it is now. */
    name: string;
    /** The plate's look as it is now. */
    initial: PlateLook;
    /** Styles already on the pile. */
    saved: readonly SavedStyle[];
}
const props = defineProps<Props>();
const emit = defineEmits<{ commit: [name: string, look: PlateLook]; close: [] }>();

const text = ref(props.name);
const look = ref<PlateLook>({ ...props.initial });
const stage = ref<HTMLCanvasElement | null>(null);
const field = ref<HTMLInputElement | null>(null);
const hover_text = ref<string | null>(null);
let desk: PlateDesk | null = null;

const pile = computed<PileEntry[]>(() => [
    ...BLANK_PANELS.map(panel => ({ id: `blank:${panel.id}`, name: panel.name, look: { ...DEFAULT_LOOK, panel_id: panel.id }, sample: '', is_blank: true })),
    ...props.saved.map(style => ({ id: style.id, name: style.name, look: { panel_id: style.panel_id, stencil_id: style.stencil_id, pen_id: style.pen_id }, sample: 'Bench', is_blank: false })),
]);
const current_pile_id = computed(() => pile_match(look.value, props.saved));

/** The look changes: a blank panel swaps only the panel (the pen and stencil in hand stay); a saved style swaps the whole look. */
function apply(kind: DeskKind, id: string): void {
    if (kind === 'pen') look.value = { ...look.value, pen_id: id };
    else if (kind === 'stencil') look.value = { ...look.value, stencil_id: id };
    else {
        const entry = pile.value.find(candidate => candidate.id === id);
        if (entry !== undefined) look.value = entry.is_blank ? { ...look.value, panel_id: entry.look.panel_id } : { ...entry.look };
    }
}
/** With the 3D desk the thing flies over to the plate first; without it the change is immediate. */
function choose(kind: DeskKind, id: string): void { if (desk !== null) desk.play(kind, id); else apply(kind, id); }
function commit(): void { emit('commit', text.value.trim() === '' ? props.name : text.value.trim(), { ...look.value }); }
function push(): void { desk?.set_state({ text: text.value, look: look.value, pile_id: current_pile_id.value }); }

watch([text, look], push, { deep: true });
watch(pile, entries => { desk?.set_pile(entries); push(); });
onMounted(() => {
    if (stage.value !== null) {
        try {
            desk = new PlateDesk(stage.value, { apply, leave: commit, focus_text: () => field.value?.focus(), hover: words => { hover_text.value = words; } }, { text: text.value, look: look.value, pile_id: current_pile_id.value });
            desk.set_pile(pile.value);
            push();
            if (import.meta.env.DEV) (window as unknown as { __plateDesk?: unknown }).__plateDesk = { where: (kind: DeskKind | 'plate', id: string) => desk?.where(kind, id) ?? null };
        } catch (error: unknown) {
            console.error('Error in PlateWorkbench.vue:onMounted, the 3D desk could not start', error);
            desk = null;
        }
    }
    field.value?.focus(); field.value?.select();
});
onBeforeUnmount(() => {
    desk?.dispose(); desk = null;
    if (import.meta.env.DEV) delete (window as unknown as { __plateDesk?: unknown }).__plateDesk;
});
</script>

<style scoped>
.desk { position: absolute; inset: 0; z-index: 14; background: #120c07; color: #f2e8d8; }
.desk__stage { position: absolute; inset: 0; width: 100%; height: 100%; display: block; touch-action: none; }
.desk__hint { position: absolute; top: 0.9rem; left: 50%; transform: translateX(-50%); margin: 0; max-width: 46rem; text-align: center; opacity: 0.85; text-shadow: 0 1px 3px #000; pointer-events: none; }
.desk__label { position: absolute; bottom: 4.5rem; left: 50%; transform: translateX(-50%); margin: 0; padding: 0.25rem 0.7rem; background: rgba(18, 12, 7, 0.8); border-radius: 4px; pointer-events: none; }
.desk__bar { position: absolute; bottom: 1rem; left: 50%; transform: translateX(-50%); display: flex; gap: 0.5rem; }
/* Present for typing and for tests, but not seen: the plate itself shows the text. */
.desk__typing { position: absolute; left: 0; bottom: 0; width: 1px; height: 1px; opacity: 0; border: 0; padding: 0; }
.desk__keys { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
