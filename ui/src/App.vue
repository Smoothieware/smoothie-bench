<template>
  <div class="app-shell" :class="{ 'app-shell--room': is_room, 'app-shell--compact': preferences.value.density === 'compact', 'app-shell--contrast': preferences.value.theme_variant === 'dark-high-contrast' }">
    <a class="app-skip" href="#app-content" @click.prevent="skip_to_content">Skip to content</a>
    <header v-if="!is_embedded" class="app-header">
      <strong class="app-header__title"><img class="app-header__icon" :src="bench_icon" width="32" height="32" alt=""> smoothie-bench</strong>
      <nav aria-label="Main navigation">
        <RouterLink
          v-for="item in navigation" :key="item.name" :to="{ name: item.name }"
          :aria-label="item.name === 'boards' && has_board_alert ? 'Boards, a board or process needs attention' : item.label"
        >
          <component :is="item.icon" :size="16" aria-hidden="true" />
          <span>{{ item.label }}</span>
          <IconPointFilled v-if="item.name === 'boards' && has_board_alert" class="app-header__alert" :size="14" aria-hidden="true" />
        </RouterLink>
      </nav>
      <div class="app-header__machine">
        <ErrorBoundary label="Machine selector"><MachineSelector /></ErrorBoundary>
        <RouterLink
          v-for="board in selected_boards" :key="board.definition.board_id"
          class="app-header__board" :data-state="board.status.state"
          :to="{ name: 'board_detail', params: { board_id: board.definition.board_id } }"
        >{{ board.definition.board_id }} {{ format_state(board.status.state) }}</RouterLink>
        <span class="app-header__connection" role="status" data-testid="bench-connection">
          <IconPlugConnected v-if="system.connection_state === 'open'" :size="16" aria-hidden="true" />
          <IconPlugConnectedX v-else :size="16" aria-hidden="true" />
          {{ connection_label }}
        </span>
        <button type="button" class="app-header__mute" :aria-pressed="is_muted" :title="is_muted ? 'Sounds are muted' : 'Mute sounds'" aria-label="Mute sounds" data-testid="mute-sounds" @click="toggle_mute">
          <IconVolumeOff v-if="is_muted" :size="16" aria-hidden="true" /><IconVolume v-else :size="16" aria-hidden="true" />
        </button>
        <DiagnosticsDrawer v-if="preferences.value.developer_mode && diagnostics !== null" :diagnostics="diagnostics" />
      </div>
    </header>
    <ShellBanners v-if="!is_embedded" />
    <RouterView id="app-content" tabindex="-1" />
    <BenchStatusBar v-if="!is_embedded" />
    <CommandPalette />
    <GlobalDialogHost />
    <Toast position="bottom-right" />
  </div>
</template>

<script setup lang="ts">
// External
import { IconAdjustmentsHorizontal, IconBuildingWarehouse, IconCpu, IconCube3dSphere, IconPlayerRecord, IconPlugConnected, IconPlugConnectedX, IconPointFilled, IconSettings, IconVolume, IconVolumeOff } from '@tabler/icons-vue';
import { storeToRefs } from 'pinia';
import Toast from 'primevue/toast';
import { useToast } from 'primevue/usetoast';
import { computed, defineAsyncComponent, inject, onBeforeUnmount, onMounted, provide, watch } from 'vue';
import { RouterLink, RouterView, useRoute, useRouter } from 'vue-router';

// Ours
import bench_icon from './assets/bench-icon.svg';
import ErrorBoundary from './components/ErrorBoundary.vue';
import CommandPalette from './components/shell/CommandPalette.vue';
import BenchStatusBar from './components/shell/BenchStatusBar.vue';
import GlobalDialogHost from './components/shell/GlobalDialogHost.vue';
import MachineSelector from './components/shell/MachineSelector.vue';
import ShellBanners from './components/shell/ShellBanners.vue';
import { use_commands } from './composables/use_commands';
import { format_state } from './format/format';
import { diagnostics_key } from './services/diagnostics_service';
import { is_muted, set_muted } from './sound';
import { use_bench_sounds } from './sound/use_bench_sounds';
import { use_boards_store } from './stores/boards';
import { use_jobs_store } from './stores/jobs';
import { use_processes_store } from './stores/processes';
import { use_session_store } from './stores/session';
import { use_system_store } from './stores/system';
import { ui_preferences_key, use_ui_preferences_store } from './stores/ui_preferences';
import { carries_files } from './workshop/program_import';
import './styles/pixel_os.css';

const router = useRouter();
use_bench_sounds();
function toggle_mute(): void { set_muted(!is_muted.value); }
const route = useRoute();
/** In the workshop the room has the whole window; the bars come out when the pointer or keyboard goes to them. */
const is_room = computed(() => route.name === 'workshop');
/** Pages inside the workshop computer load with ?embed=1 and hide the application chrome. */
/** Read from the address too: the router resolves a heavy lazy page late, and the chrome must not flash first. */
const embedded_at_load = new URLSearchParams(window.location.search).get('embed') === '1';
const is_embedded = computed(() => route.query.embed === '1' || (embedded_at_load && route.query.embed === undefined && route.matched.length === 0));
/** Inside the workshop computer, Escape pressed in the page is handed to the computer window around it. */
function forward_escape(event: KeyboardEvent): void {
    if (is_embedded.value && event.key === 'Escape') window.parent.postMessage({ type: 'workshop-escape' }, window.location.origin);
}
/** A file dragged over an embedded page belongs to the laptop around it, which then covers the page. */
function forward_file_drag(event: DragEvent): void {
    if (!is_embedded.value || !carries_files(event.dataTransfer)) return;
    event.preventDefault();
    if (event.type !== 'drop') window.parent.postMessage({ type: 'workshop-file-drag' }, window.location.origin);
}
const FILE_DRAG_EVENTS = ['dragenter', 'dragover', 'drop'] as const;
onMounted(() => {
    window.addEventListener('keydown', forward_escape);
    for (const name of FILE_DRAG_EVENTS) window.addEventListener(name, forward_file_drag);
});
/** An embedded page is an app on the workshop computer: it takes the computer's pixel look (styles/pixel_os.css). */
watch(is_embedded, embedded => {
    document.documentElement.classList.toggle('pixel-os', embedded);
    document.body.classList.toggle('pixel-os__content', embedded);
}, { immediate: true });
onBeforeUnmount(() => {
    window.removeEventListener('keydown', forward_escape);
    for (const name of FILE_DRAG_EVENTS) window.removeEventListener(name, forward_file_drag);
});
const boards = use_boards_store();
const jobs = use_jobs_store();
const processes = use_processes_store();
const system = use_system_store();
const session = use_session_store();
const preferences = use_ui_preferences_store();
const DiagnosticsDrawer = defineAsyncComponent(() => import('./components/shell/DiagnosticsDrawer.vue'));
const diagnostics = inject(diagnostics_key, null);
const toast = diagnostics === null ? null : useToast();
provide(ui_preferences_key, storeToRefs(preferences).value);
void preferences.load();
const all_navigation = [
    { name: 'workshop', label: 'Workshop', icon: IconBuildingWarehouse },
    { name: 'simulation', label: 'Simulation', icon: IconCube3dSphere },
    { name: 'configuration', label: 'Configuration', icon: IconAdjustmentsHorizontal },
    { name: 'boards', label: 'Boards', icon: IconCpu },
    { name: 'recordings', label: 'Recordings', icon: IconPlayerRecord },
    { name: 'settings', label: 'Settings', icon: IconSettings },
];
// The Simulation page is for developers; players watch their machines in the workshop.
const navigation = computed(() => all_navigation.filter(item => item.name !== 'simulation' || preferences.value.developer_mode));
const has_board_alert = computed(() => boards.has_board_problem || processes.has_process_problem);
const selected_boards = computed(() => boards.boards.filter(board => session.session?.board_ids.includes(board.definition.board_id)));
const connection_label = computed(() => ({
    idle: 'Disconnected', connecting: 'Connecting…', open: 'Connected', reconnecting: 'Reconnecting…', closed: 'Disconnected',
})[system.connection_state]);
const cleanups: (() => void)[] = [];

watch(() => preferences.value.developer_mode, enabled => diagnostics?.enable(enabled), { immediate: true });

/** Moves keyboard focus past the global controls to the active route. */
function skip_to_content(): void {
    document.getElementById('app-content')?.focus();
}

use_commands(() => navigation.value.map(item => ({
    command_id: `page-${item.name}`, label: `Go to ${item.label}`, run: () => void router.push({ name: item.name }),
})));

onMounted(() => {
    if (diagnostics !== null && toast !== null) {
        cleanups.push(diagnostics.notify_with(message => {
            toast.add({ severity: 'error', summary: 'smoothie-bench error', detail: message, life: 5000 });
        }));
    }
    cleanups.push(boards.follow(), processes.follow(), jobs.follow());
    const refresh = () => { void boards.load(); void processes.load(); };
    cleanups.push(system.start(refresh));
    void boards.load();
});
onBeforeUnmount(() => {
    for (const cleanup of cleanups.splice(0)) cleanup();
});
</script>

<style>
:root { color-scheme: dark; }
body { margin: 0; background: #111316; color: #dde2e8; font-family: system-ui, sans-serif; }
.app-shell :focus-visible { outline: 2px solid #9cc7ff; outline-offset: 3px; }
.app-skip { position: absolute; z-index: 20; top: 0.4rem; left: 0.4rem; transform: translateY(-200%); padding: 0.4rem; color: #ecf4ff; background: #283241; }
.app-skip:focus { transform: none; }
.app-shell { display: flex; flex-direction: column; height: 100dvh; }
.app-shell--compact .app-header { gap: 0.2rem 0.6rem; padding: 0.15rem 0.65rem; }
.app-shell--compact .bench-status { padding: 0.15rem 0.65rem; }
.app-shell--contrast { color: #fff; background: #07090c; --p-text-color: #fff; --p-text-muted-color: #d3dae2; }
.app-shell--contrast .app-header, .app-shell--contrast .bench-status { border-color: #a4afbd; }
.app-shell--contrast :focus-visible { outline: 2px solid #fff3a2; outline-offset: 3px; }
.app-shell > main { flex: 1; min-height: 0; overflow: auto; }
.app-shell > header, .app-shell > footer { flex-shrink: 0; }
.app-shell--room > header, .app-shell--room > footer { position: absolute; left: 0; right: 0; z-index: 10; opacity: 0; transition: opacity 0.18s; }
/* Parts waiting outside the room must not let focus scroll it away. A view lower than the room may still scroll. */
@media (min-height: 28rem) { .app-shell--room > main { overflow: clip; } }
.app-shell--room > header { top: 0; transform: translateY(calc(6px - 100%)); }
.app-shell--room > footer { bottom: 0; transform: translateY(calc(100% - 6px)); }
.app-shell--room > header:hover, .app-shell--room > footer:hover, .app-shell--room > header:focus-within, .app-shell--room > footer:focus-within { opacity: 1; transform: none; }
.app-header { display: flex; flex-wrap: wrap; align-items: center; gap: 0.35rem 1.1rem; min-height: 2.6rem; padding: 0.35rem 1rem; box-sizing: border-box; background: #1b1e22; border-bottom: 1px solid #262a30; }
.app-header__title { display: inline-flex; align-items: center; gap: 0.35rem; }
.app-header__icon { image-rendering: pixelated; }
.app-header nav { display: flex; flex-wrap: wrap; gap: 0.2rem 0.8rem; font-size: 0.85rem; }
.app-header nav a { display: inline-flex; align-items: center; gap: 0.3rem; padding-block: 0.25rem; color: #a9cbf5; text-decoration: none; border-bottom: 2px solid transparent; }
.app-header nav a.router-link-active { color: #fff; border-color: #9cc7ff; }
.app-header__alert { color: #ff9a8b; }
.app-header__machine { display: flex; flex-wrap: wrap; align-items: center; margin-inline-start: auto; gap: 0.55rem; }
.app-header__mute { display: inline-flex; background: none; border: 1px solid #3a434b; color: #dde2e8; border-radius: 0.3rem; padding: 0.2rem 0.35rem; cursor: pointer; }
.app-header__connection, .app-header__board { display: inline-flex; align-items: center; gap: 0.3rem; font-size: 0.75rem; white-space: nowrap; }
.app-header__board { border: 1px solid #3a434b; color: #dde2e8; border-radius: 0.3rem; padding: 0.2rem 0.35rem; }
.app-header__board[data-state="running"] { color: #a3e4b7; border-color: #38644a; }
.app-header__board[data-state="failed"], .app-header__board[data-state="crashed"] { color: #ffb4a8; border-color: #7d443a; }
main { padding: 1rem; }
@media (prefers-reduced-motion: reduce) {
  .app-shell *, .app-shell *::before, .app-shell *::after { scroll-behavior: auto !important; animation-duration: 0.01ms !important; transition-duration: 0.01ms !important; }
}
</style>
