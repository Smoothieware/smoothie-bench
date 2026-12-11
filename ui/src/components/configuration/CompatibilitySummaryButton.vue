<template>
  <router-link to="/configuration/compatibility" class="compat" :class="{ 'compat--stale': !editor.is_report_current }" data-testid="compatibility-summary">
    <template v-if="counts === null"><IconHelpCircle :size="16" /> Not checked</template>
    <template v-else>
      <span class="compat__errors"><IconCircleX :size="16" /> {{ counts.errors }} errors</span>
      <span class="compat__warnings"><IconAlertTriangle :size="16" /> {{ counts.warnings }} warnings</span>
      <span><IconInfoCircle :size="16" /> {{ counts.infos }} notes</span>
    </template>
    <IconLoader2 v-if="editor.is_checking" :size="16" aria-label="checking" />
  </router-link>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCircleX, IconHelpCircle, IconInfoCircle, IconLoader2 } from '@tabler/icons-vue';
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../stores/definition_editor';

const editor = use_definition_editor_store();
/** Definition findings plus config file findings. */
const counts = computed(() => {
    const report = editor.report;
    if (report === null) return null;
    const files = report.compatibility?.summary;
    return {
        errors: report.errors.length + (files?.errors ?? 0),
        warnings: report.warnings.filter(item => item.severity === 'warning').length + (files?.warnings ?? 0),
        infos: report.warnings.filter(item => item.severity !== 'warning').length + (files?.infos ?? 0),
    };
});
</script>

<style scoped>
.compat, .compat span { display: inline-flex; align-items: center; gap: 0.3rem; }
.compat { gap: 0.75rem; color: var(--p-text-color); text-decoration: none; font-size: 0.85rem; }
.compat--stale { opacity: 0.6; }
.compat__errors { color: var(--p-red-400); }
.compat__warnings { color: var(--p-orange-400); }
</style>
