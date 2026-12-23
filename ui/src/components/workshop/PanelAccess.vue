<template>
  <div class="panel-access" @keydown.stop>
    <span role="status">{{ description }}</span>
    <button type="button" aria-label="Feed dial" data-testid="feed-focus" @focus="dial?.warm(id)" @blur="dial?.cancel()" @keydown="key">
      Feed · {{ percent }} · arrows ±1, Page Up/Down ±5, Home 100%
    </button>
    <button type="button" :aria-pressed="lit" @click="emit('light')">Work light</button>
    <button type="button" @click="emit('stop')">Emergency stop</button>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DialGesture } from '../../three/workshop/panel_dial_gesture';
import { phase_symbol } from '../../three/workshop/stack_light_phase';
import { use_machine_monitor } from '../../workshop/machine_monitor';
import { dial_label, shown_percent } from '../../workshop/override_dial';

const props = defineProps<{ id: string; dial: DialGesture | null; lit: boolean }>();
const emit = defineEmits<{ light: []; stop: [] }>();
const monitor = use_machine_monitor();
const description = computed(() => {
    const row = monitor?.rows.get(props.id);
    return row ? [row.name, phase_symbol(row.phase), row.phase === 'ready' ? 'Ready' : row.label, row.detail].filter(Boolean).join(' · ') : '';
});
const percent = ref('Unavailable');
watch(() => props.dial, (dial, _old, cleanup) => {
    if (!dial) return;
    const update = (id: string): void => {
        if (id === props.id) percent.value = dial_label(shown_percent(dial.state(id)));
    };
    update(props.id);
    cleanup(dial.listen(update));
}, { immediate: true });

/** Keyboard equivalents share the physical knob's confirmation state. */
function key(event: KeyboardEvent): void {
    const { dial, id } = props;
    if (!dial) return;
    const delta = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 5, PageDown: -5 }[event.key];
    if (delta) dial.step(id, delta);
    else if (event.key === 'Home') dial.reset(id);
    else if (event.key === 'Enter') dial.enter(id);
    else if (event.key === 'Escape') { dial.cancel(); (event.currentTarget as HTMLButtonElement).blur(); }
    else return;
    event.preventDefault();
    percent.value = dial_label(shown_percent(dial.state(id)));
}
</script>

<style scoped>
.panel-access { position: absolute; clip-path: inset(50%); pointer-events: none; }
.panel-access:focus-within { clip-path: none; left: 1rem; bottom: 3rem; padding: .5rem; background: #22252c; color: white; z-index: 18; pointer-events: auto; }
.panel-access span { display: block; }
.panel-access button { background: #343840; color: white; padding: .5rem; }
.panel-access button:focus-visible { outline: 2px solid #ffc44d; }
</style>
