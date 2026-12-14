<template>
  <aside v-if="screen !== null" class="control-dock" :style="{ width: `${dock_px}px` }" role="dialog" aria-label="Machine control screen" data-testid="control-dock" tabindex="-1" @keydown.esc="close">
    <header class="control-dock__bar">
      <strong>{{ machine?.name ?? 'Control screen' }} · {{ screen.size }}&Prime; touch screen</strong>
      <span :data-state="link_state" data-testid="control-dock-state">{{ state_text }}</span>
      <a :href="url" target="_blank" rel="noopener" class="control-dock__pop" aria-label="Open the control screen in its own tab" data-testid="control-dock-popout"><IconExternalLink :size="16" aria-hidden="true" /></a>
      <Button size="small" text rounded aria-label="Close the control screen (Esc)" data-testid="control-dock-close" @click="close"><IconX :size="16" aria-hidden="true" /></Button>
    </header>
    <p v-if="control.notice !== null" class="control-dock__note" role="status" data-testid="control-dock-notice">{{ control.notice }}</p>
    <p v-if="is_missing" class="control-dock__note" role="alert" data-testid="control-dock-missing">The control screen software is not installed in this bench. Run <code>tools/stage_control.sh</code> and reload.</p>
    <p v-else-if="board === null" class="control-dock__note" role="status" data-testid="control-dock-off">The machine is switched off, so the screen has no board to talk to. Switch it on and the screen connects by itself.</p>
    <div class="control-dock__frame" :style="{ aspectRatio: `${screen.width} / ${screen.height}` }">
      <iframe v-if="!is_missing && is_ready && board !== null" :key="url" ref="frame" :src="url" title="smoothie-control touch screen" allow="fullscreen" data-testid="control-dock-frame" @load="on_load" />
    </div>
  </aside>
</template>

<script setup lang="ts">
// External
import { IconExternalLink, IconX } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import type { BoardView, MachineDefinition } from '@shared-types/generated';
import { use_control_screen_store } from '../../stores/control_screen';
import { use_machine_store } from '../../stores/machine';
import { use_services } from '../../services';
import { use_workshop_store } from '../../stores/workshop';
import { board_endpoints, embed_url, interface_set_for } from '../../workshop/control_screen';
import { panel_command } from '../../workshop/panel_actions';

/** Inputs. */
interface Props {
    /** The machine whose panel carries the screen, when the page knows it (the room names it by the click). */
    machine_id?: string;
}
const props = defineProps<Props>();
const control = use_control_screen_store();
const services = use_services();
const store = use_workshop_store();
const machine_store = use_machine_store();
const frame = ref<HTMLIFrameElement | null>(null);
const board = ref<BoardView | null>(null);
const is_missing = ref(false);
const link_state = ref<'idle' | 'connected' | 'connecting'>('idle');

const screen = computed(() => control.screen);
const dock_px = computed(() => control.dock_px);
const machine = computed(() => store.items.find(item => item.location !== 'trash' && typeof item.kind !== 'string' && 'machine' in item.kind
    && (control.machine_id !== null ? item.item_id === control.machine_id : item.kind.machine.machine_id === props.machine_id)) ?? null);
const loaded = ref<MachineDefinition | null>(null);
/** Whether the definition lookup finished: the frame loads once, with the right interface, never twice (two loads clash over the app's browser storage). */
const is_ready = ref(false);
const definition = computed<MachineDefinition | null>(() => loaded.value ?? machine_store.definition);
const interface_id = computed(() => (definition.value === null ? 'universal' : interface_set_for(definition.value)));
const url = computed(() => (screen.value === null ? '' : embed_url(screen.value, interface_id.value, board.value, definition.value)));
const state_text = computed(() => (board.value === null ? 'machine off' : link_state.value === 'connected' ? 'connected' : 'connecting'));

function close(): void { control.close(); }

/** The page inside the frame may talk back: Esc closes the dock. */
function on_message(event: MessageEvent): void {
    if (event.origin !== window.location.origin || event.source !== frame.value?.contentWindow) return;
    const data: unknown = event.data;
    if (typeof data !== 'object' || data === null) return;
    const message = data as { type?: unknown; state?: unknown };
    if (message.type === 'control.escape') close();
    else if (message.type === 'control.connection') link_state.value = message.state === 'connected' ? 'connected' : 'connecting';
}

function on_load(): void { link_state.value = board.value === null ? 'idle' : 'connecting'; }

/** Looks for the board of the machine whenever the dock opens (a machine switched on later is picked up by the poll). */
async function find_board(): Promise<void> {
    const kind = machine.value?.kind;
    if (kind === undefined || typeof kind === 'string' || !('machine' in kind)) { board.value = null; return; }
    const board_id = kind.machine.board_ids[0];
    board.value = board_id === undefined ? null : await store.find_board(board_id);
}

/** Whether the bench has the control web app staged. */
async function check_staged(): Promise<void> {
    is_missing.value = !await services.system.is_control_app_staged();
}

/** The machine's definition, which tells what kind of machine it is and so which interface set to show. */
async function load_definition(): Promise<void> {
    const kind = machine.value?.kind;
    const id = kind === undefined || typeof kind === 'string' || !('machine' in kind) ? null : kind.machine.machine_id;
    if (id === null) { loaded.value = null; is_ready.value = true; return; }
    const found = await services.definitions.get(id);
    loaded.value = found.is_ok ? found.value.definition : null;
    is_ready.value = true;
}

/** Esc steps back: it closes the dock before the room reacts to it. */
function on_escape(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !control.is_open) return;
    event.stopPropagation();
    close();
}

/** C toggles the dock: it closes an open one and reopens the last closed one (never while typing). */
function on_shortcut(event: KeyboardEvent): void {
    if (event.key.toLowerCase() !== 'c' || event.ctrlKey || event.metaKey || event.altKey) return;
    const target = event.target as HTMLElement | null;
    if (target !== null && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))) return;
    if (control.is_open) close(); else if (!control.reopen()) return;
    event.preventDefault();
}

/** Carries out a panel button: it switches the output through a short connection to the machine's own board. */
async function on_press(): Promise<void> {
    const pressed = control.press;
    if (pressed === null) return;
    const key = `${pressed.machine_id}:${pressed.name}`;
    const turn_on = !control.button_on[key];
    const command = panel_command(pressed.name, turn_on);
    if (command === null) { control.notice = `The ${pressed.name.replace('_', ' ')} button has no function on the simulated board.`; return; }
    const item = store.items.find(candidate => candidate.item_id === pressed.machine_id);
    const kind = item?.kind;
    const board_id = kind === undefined || typeof kind === 'string' || !('machine' in kind) ? undefined : kind.machine.board_ids[0];
    const target = board_id === undefined ? null : await store.find_board(board_id);
    if (target === null) { control.notice = 'The machine is switched off: its buttons have nothing to act on.'; return; }
    const ws = board_endpoints(target).ws;
    if (ws === null) { control.notice = 'The machine\'s board has no network address yet.'; return; }
    control.notice = null;
    const connection = services.board_control.connect(ws, {
        on_open: () => { connection.send(command); control.button_on = { ...control.button_on, [key]: turn_on }; setTimeout(() => connection.close(), 1500); },
        on_text: () => undefined,
        on_close: () => undefined,
    });
}
watch(() => control.press, () => { void on_press(); });

let timer: ReturnType<typeof setInterval> | null = null;
watch(() => control.is_open, open => {
    if (timer !== null) { clearInterval(timer); timer = null; }
    is_ready.value = false;
    if (!open) return;
    void check_staged();
    void find_board();
    void load_definition();
    timer = setInterval(() => { void find_board(); }, 3000);
}, { immediate: true });
const on_resize = (): void => control.set_viewport(window.innerWidth);
onMounted(() => { if (import.meta.env.DEV) (window as unknown as { __control?: unknown }).__control = { press: (name: string, id: string) => control.press_button(name, id) };
    window.addEventListener('message', on_message); window.addEventListener('keydown', on_escape, true); window.addEventListener('keydown', on_shortcut); window.addEventListener('resize', on_resize); on_resize(); void store.load(); });
onBeforeUnmount(() => {
    window.removeEventListener('message', on_message);
    window.removeEventListener('keydown', on_escape, true);
    window.removeEventListener('keydown', on_shortcut);
    window.removeEventListener('resize', on_resize);
    if (timer !== null) clearInterval(timer);
    control.close();
});
</script>

<style scoped>
.control-dock { position: fixed; top: 3.2rem; right: 0.75rem; bottom: 3rem; z-index: 11; display: flex; flex-direction: column; gap: 0.5rem; padding: 0.6rem; background: color-mix(in srgb, var(--p-surface-900, #151515) 94%, transparent); color: var(--p-surface-0, #fff); border-radius: 0.8rem; box-shadow: 0 0.6rem 2rem rgb(0 0 0 / 0.45); outline: none; overflow: auto; }
.control-dock__bar { display: flex; align-items: center; gap: 0.5rem; font-size: 0.85rem; }
.control-dock__bar strong { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.control-dock__bar [data-state='connected'] { color: #6fd08c; }
.control-dock__pop { color: inherit; display: inline-flex; padding: 0.3rem; }
.control-dock__note { margin: 0; font-size: 0.8rem; opacity: 0.85; }
.control-dock__frame { width: 100%; background: #000; border-radius: 0.5rem; overflow: hidden; border: 0.35rem solid #050505; box-sizing: border-box; }
.control-dock__frame iframe { width: 100%; height: 100%; border: 0; display: block; }
</style>
