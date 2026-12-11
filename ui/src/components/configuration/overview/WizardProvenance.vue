<template>
  <section aria-labelledby="wizard-provenance-heading" data-testid="wizard-provenance">
    <h3 id="wizard-provenance-heading">Wizard provenance</h3>
    <dl>
      <div><dt>Origin</dt><dd>Machine design wizard</dd></div>
      <div><dt>Saved catalogue</dt><dd>{{ catalogue_version }}</dd></div>
      <template v-if="advice">
        <div>
          <dt>Forced findings</dt>
          <dd><RouterLink to="/configuration/compatibility" data-testid="wizard-forced-count">{{ forced_count }}</RouterLink></dd>
        </div>
        <div>
          <dt>Unmodelled tools</dt>
          <dd v-if="advice.unmodelled_tools === null">Unknown for this catalogue version</dd>
          <dd v-else-if="advice.unmodelled_tools.length === 0">None</dd>
          <dd v-else><ul><li v-for="tool in advice.unmodelled_tools" :key="tool">{{ tool }}</li></ul></dd>
        </div>
      </template>
    </dl>
    <p v-if="is_loading" role="status">Loading wizard findings…</p>
    <div v-else-if="is_stale" role="status">
      <p>The machine was saved elsewhere. Reload it to see the current wizard details.</p>
      <Button label="Reload saved machine" size="small" text :disabled="!can_reload" @click="void reload_machine()" />
    </div>
    <div v-else-if="issue">
      <p role="alert">{{ issue }}</p>
      <Button label="Retry wizard details" size="small" text @click="retry()" />
    </div>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import { use_saved_design_advice } from '../../../composables/use_saved_design_advice';

defineProps<{ catalogue_version: string }>();
const { advice, is_stale, is_loading, issue, can_reload, retry, reload_machine } = use_saved_design_advice();
const forced_count = computed(() => advice.value?.findings.filter(finding => finding.acknowledged).length ?? 0);
</script>

<style scoped>
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: 0.75rem; }
dt { color: var(--p-text-muted-color); font-size: 0.85rem; }
dd { margin: 0.25rem 0 0; overflow-wrap: anywhere; }
dd ul { margin: 0; padding-inline-start: 1.15rem; }
</style>
