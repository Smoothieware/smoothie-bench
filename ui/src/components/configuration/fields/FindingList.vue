<template>
  <FindingMessage v-if="findings.length > 0" :findings="findings" />
</template>

<script setup lang="ts">
// Ours
import { use_findings_for } from '../../../composables/use_findings_for';
import FindingMessage from './FindingMessage.vue';

/** The findings about a part of the definition that has no single field. */
const props = defineProps<{ path: string }>();
const findings = use_findings_for(() => props.path);
</script>
