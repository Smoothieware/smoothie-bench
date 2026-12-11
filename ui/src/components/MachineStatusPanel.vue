<template>
  <section class="status" aria-label="Machine status" data-testid="machine-status">
    <h2><IconGauge :size="16" /> Peripherals and inputs</h2>
    <ul class="status__list">
      <li v-for="spindle in spindles" :key="spindle.peripheral_id" data-testid="spindle">
        <IconRotateClockwise :size="14" :class="{ 'status__on': spindle.is_on }" />
        {{ spindle.peripheral_id }}: {{ spindle.is_on ? 'on' : 'off' }}, {{ format_rpm(spindle.value) }}
      </li>
      <li v-for="heater in heaters" :key="heater.peripheral_id" data-testid="heater">
        <IconTemperature :size="14" :class="{ 'status__on': heater.is_on }" />
        {{ heater.peripheral_id }}: {{ temperature_text(heater.value) }}
      </li>
      <li v-if="spindles.length === 0 && heaters.length === 0" class="status__muted">No spindle or heater</li>
    </ul>
    <template v-if="parts !== undefined && parts.feeders.length > 0">
      <h3>Pick and place</h3>
      <ul class="status__list" data-testid="parts">
        <li v-for="feeder in parts.feeders" :key="feeder.feeder_id">{{ feeder.feeder_id }}: {{ feeder.remaining }} parts left</li>
        <li>{{ parts.holding.length > 0 ? `holding a part (${parts.holding.join(', ')})` : 'no part held' }}, {{ parts.placed_total }} placed</li>
      </ul>
    </template>
    <h3>Endstops and probes</h3>
    <ul class="status__lamps">
      <li v-for="lamp in lamps" :key="`${lamp.kind}:${lamp.id}`" :data-testid="`lamp-${lamp.id}`" :data-triggered="lamp.is_triggered">
        <span :class="['status__lamp', { 'status__lamp--on': lamp.is_triggered }]" aria-hidden="true" />
        {{ lamp.id }} <span class="status__muted">({{ lamp.kind }})</span>
      </li>
      <li v-if="lamps.length === 0" class="status__muted">None</li>
    </ul>
  </section>
</template>

<script setup lang="ts">
// External
import { IconGauge, IconRotateClockwise, IconTemperature } from '@tabler/icons-vue';

// Ours
import type { PartsView, PeripheralView } from '@shared-types/generated';
import { format_rpm, MISSING } from '../format/format';
import { display_unit } from '../format/units';
import type { SensorLamp } from '../stores/machine';
import { use_view_preferences } from '../stores/ui_preferences';

/** Inputs. */
interface Props {
    /** Spindle peripherals. */
    spindles: PeripheralView[];
    /** Heater peripherals. */
    heaters: PeripheralView[];
    /** Endstop and probe lamps. */
    lamps: SensorLamp[];
    /** Pick and place parts. */
    parts?: PartsView;
}

defineProps<Props>();
const preferences = use_view_preferences();

/** Formats the simulated heater's Celsius reading in the selected display unit. */
function temperature_text(value: number | null): string {
    if (value === null || !Number.isFinite(value)) return MISSING;
    const unit = display_unit('°C', preferences.value);
    return `${unit.display(value).toFixed(1)} ${unit.label}`;
}
</script>

<style scoped>
.status h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.status h3 { margin: 0.75rem 0 0.35rem; font-size: 0.85rem; color: #9aa3ad; font-weight: 500; }
.status ul { list-style: none; margin: 0; padding: 0; font-size: 0.85rem; display: grid; gap: 0.25rem; }
.status li { display: flex; align-items: center; gap: 0.35rem; }
.status__on { color: #7ddc8b; }
.status__muted { color: #9aa3ad; }
.status__lamps { grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr)); }
.status__lamp { width: 0.7rem; height: 0.7rem; border-radius: 50%; background: #343a42; border: 1px solid #4a525c; }
.status__lamp--on { background: #ff6b5a; border-color: #ff9d90; box-shadow: 0 0 6px #ff6b5a; }
</style>
