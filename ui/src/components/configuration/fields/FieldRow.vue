<template>
  <div class="field-row" :data-field-path="path">
    <label :id="`${id}-label`" :for="id" class="field-row__label">{{ label }}<span v-if="is_required" aria-hidden="true"> *</span></label>
    <div class="field-row__control">
      <slot
        :id="id" :labelledby="`${id}-label`" :describedby="describedby" :is_disabled="is_read_only"
        :is_invalid="findings.some(item => item.severity === 'error')"
      />
      <slot name="chip" />
    </div>
    <small v-if="help" :id="`${id}-help`" class="field-row__help">{{ help }}</small>
    <FindingMessage v-if="findings.length > 0" :id="`${id}-findings`" :findings="findings" class="field-row__findings" />
  </div>
</template>

<script setup lang="ts">
// External
import { computed, inject, ref, useId } from 'vue';

// Ours
import { use_findings_for } from '../../../composables/use_findings_for';
import { builder_read_only_key } from '../builder_keys';
import FindingMessage from './FindingMessage.vue';

/** One labelled setting of the definition. */
const props = defineProps<{ label: string; path: string; help?: string; is_required?: boolean }>();

const id = `field-${useId()}`;
const is_read_only = inject(builder_read_only_key, ref(false));
const findings = use_findings_for(() => props.path);
const describedby = computed(() => {
    const parts = [props.help ? `${id}-help` : '', findings.value.length > 0 ? `${id}-findings` : ''];
    return parts.filter(part => part !== '').join(' ') || undefined;
});
</script>

<style scoped>
.field-row { display: grid; grid-template-columns: minmax(9rem, 13rem) 1fr; gap: 0.15rem 0.75rem; align-items: center; padding: 0.2rem 0; }
.field-row__control { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; min-width: 0; }
.field-row__label { font-size: 0.9rem; }
.field-row__help, .field-row__findings { grid-column: 2; }
.field-row__help { color: var(--p-text-muted-color); }
@media (max-width: 40rem) {
    .field-row { grid-template-columns: minmax(0, 1fr); }
    .field-row__help, .field-row__findings { grid-column: 1; }
}
</style>
