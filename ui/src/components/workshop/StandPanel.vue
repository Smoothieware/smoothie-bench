<template>
  <section class="stand" aria-label="Table under this machine" data-testid="stand-panel">
    <strong>Table</strong>
    <div class="stand__row" role="radiogroup" aria-label="Table size">
      <Button size="small" label="Automatic" :severity="stand.height_mode === 'auto' ? 'primary' : 'secondary'" role="radio" :aria-checked="stand.height_mode === 'auto'" :disabled="disabled" data-testid="stand-auto" @click="emit('edit', { mode: 'auto', top_height_mm: null, profile_mm: null })" />
      <Button size="small" label="Manual" :severity="stand.height_mode === 'manual' ? 'primary' : 'secondary'" role="radio" :aria-checked="stand.height_mode === 'manual'" :disabled="disabled" data-testid="stand-manual" @click="apply_manual" />
    </div>
    <p class="stand__facts" data-testid="stand-facts">Top {{ stand.top_mm[0] }} x {{ stand.top_mm[1] }} mm, {{ stand.top_height_mm }} mm high, {{ stand.profile_mm }} mm profile.</p>
    <template v-if="stand.height_mode === 'manual'">
      <label>Height (mm) <InputNumber v-model="height" :min="300" :max="1200" :step="10" :disabled="disabled" input-id="stand-height" data-testid="stand-height" /></label>
      <label>Profile (mm)
        <select v-model.number="profile" :disabled="disabled" data-testid="stand-profile"><option v-for="side in PROFILES" :key="side" :value="side">{{ side }}</option></select>
      </label>
      <Button size="small" label="Apply" :disabled="disabled" data-testid="stand-apply" @click="apply_manual" />
    </template>
    <p v-if="stand.note !== null" class="stand__note" role="status" data-testid="stand-note">{{ stand.note }}</p>
    <p v-if="disabled" class="stand__facts">Switch the machine off to change its table.</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputNumber from 'primevue/inputnumber';
import { ref, watch } from 'vue';

// Ours
import type { HeightMode, StandSpec } from '@shared-types/generated';

/** Inputs. */
interface Props {
    /** The table's current design. */
    stand: StandSpec;
    /** True while the machine is switched on (the server refuses edits then). */
    disabled: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ edit: [edit: { mode: HeightMode; top_height_mm: number | null; profile_mm: number | null }] }>();

const PROFILES = [20, 30, 40, 50, 60, 70, 80, 90, 100];
const height = ref(props.stand.top_height_mm);
const profile = ref(props.stand.profile_mm);
watch(() => props.stand, stand => { height.value = stand.top_height_mm; profile.value = stand.profile_mm; });

function apply_manual(): void { emit('edit', { mode: 'manual', top_height_mm: height.value, profile_mm: profile.value }); }
</script>

<style scoped>
.stand { display: grid; gap: 0.4rem; border-top: 1px solid #444a55; padding-top: 0.5rem; }
.stand__row { display: flex; gap: 0.4rem; }
.stand label { display: grid; gap: 0.2rem; font-size: 0.8rem; }
.stand__facts { margin: 0; font-size: 0.8rem; opacity: 0.75; }
.stand__note { margin: 0; font-size: 0.8rem; color: #f0b429; }
</style>
