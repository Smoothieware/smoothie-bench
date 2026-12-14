<template>
  <div class="unbox" role="dialog" aria-modal="true" aria-label="Open the parcel" data-testid="unbox" @keydown.esc="emit('close')">
    <div class="unbox__box">
      <p>{{ plan.prompt }}</p>
      <div v-if="plan.count > 0" class="unbox__parts" role="group" aria-label="Parts to remove">
        <Button v-for="n in plan.count" :key="n" :label="`${plan.kind === 'screws' ? 'Screw' : plan.kind === 'straps' ? 'Strap' : 'Cap'} ${n}`"
          :disabled="removed >= n" :severity="removed >= n ? 'secondary' : 'primary'" :data-testid="`unbox-part-${n}`" @click="remove_part" />
      </div>
      <div v-else ref="tape" class="unbox__tape" role="slider" tabindex="0" aria-label="Cut the tape" :aria-valuenow="percent" aria-valuemin="0" aria-valuemax="100"
        data-testid="unbox-tape" @pointerdown="start" @pointermove="move" @pointerup="stop" @keydown.enter.prevent="finish">
        <div class="unbox__cut" :style="{ width: `${percent}%` }" />
        <IconCut class="unbox__blade" :size="22" :style="{ left: `${percent}%` }" aria-hidden="true" />
      </div>
      <div class="unbox__actions">
        <Button label="Open instantly" text data-testid="unbox-skip" @click="finish" />
        <Button label="Leave sealed" text @click="emit('close')" />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { IconCut } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, ref } from 'vue';
import { unbox_plan } from '../../workshop/unbox_plan';
import { bench_sound } from '../../sound';

interface Props {
    /** Catalogue id of the parcel being opened. */
    catalogue_id?: string;
}
const props = withDefaults(defineProps<Props>(), { catalogue_id: 'parcel_small' });
const emit = defineEmits<{ opened: []; close: [] }>();
const plan = computed(() => unbox_plan(props.catalogue_id));
const removed = ref(0);
function remove_part(): void { bench_sound.play('screw'); removed.value += 1; if (removed.value >= plan.value.count) finish(); }
const tape = ref<HTMLElement | null>(null);
const percent = ref(0);
let is_cutting = false;

function start(event: PointerEvent): void { is_cutting = true; bench_sound.play('tape'); (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); move(event); }
function stop(): void { is_cutting = false; if (percent.value < 100) percent.value = 0; }
function move(event: PointerEvent): void {
    if (!is_cutting || tape.value === null) return;
    const rect = tape.value.getBoundingClientRect();
    percent.value = Math.max(percent.value, Math.min(100, Math.round(((event.clientX - rect.left) / rect.width) * 100)));
    if (percent.value >= 98) finish();
}
function finish(): void { percent.value = 100; is_cutting = false; emit('opened'); }
</script>

<style scoped>
.unbox { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(10, 11, 14, 0.7); z-index: 20; }
.unbox__box { background: #262a32; padding: 1.5rem; border-radius: 10px; width: min(32rem, 90%); display: grid; gap: 1rem; }
.unbox__tape { position: relative; height: 2.2rem; background: #b98a4e; border-radius: 4px; touch-action: none; cursor: grab; }
.unbox__cut { position: absolute; inset: 0 auto 0 0; background: #7d5a2c; border-radius: 4px; }
.unbox__blade { position: absolute; top: 0.4rem; transform: translateX(-50%); color: #e9ecf1; }
.unbox__parts { display: flex; gap: 0.5rem; flex-wrap: wrap; }
.unbox__actions { display: flex; justify-content: space-between; }
</style>
