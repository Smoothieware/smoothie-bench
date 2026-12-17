// External
import { computed, inject, ref, shallowRef, watch } from 'vue';

// Ours
import type { BoardView, MachineDefinition } from '@shared-types/generated';
import { use_services } from '../services';
import { use_control_screen_store } from '../stores/control_screen';
import { use_workshop_store } from '../stores/workshop';
import { board_endpoints, embed_url, interface_set_for } from './control_screen';
import { held_text, is_pace_view } from './held_simulation';
import { room_telemetry } from './room_telemetry';
import { powered_target } from './links';

/** The room names a workshop item. A simulation page names an exact session and machine definition. */
export interface DisplayContext {
    machine_id?: string;
    session_id?: string;
    session_board?: string;
    directory?: ReadonlyMap<string, BoardView>;
}

/** Retarget the iframe as one unit. Never combine one machine's axes with another board's redirect. */
export function use_control_display(context: DisplayContext) {
    const control = use_control_screen_store();
    const store = use_workshop_store();
    const services = use_services();
    const telemetry = inject(room_telemetry, null);
    const retry = ref(0);
    const staged = ref<boolean | null>(null);
    const definition = shallowRef<MachineDefinition | null>(null);
    const problem = ref('');
    const standalone = shallowRef<BoardView | null>(null);
    const held = ref<string | null>(null);
    const link_state = ref<'idle' | 'loading interface' | 'connected' | 'connecting' | 'disconnected'>('idle');

    const machine = computed(() => store.items.find(item => item.location !== 'trash' && typeof item.kind !== 'string' && 'machine' in item.kind
        && (control.machine_id !== null ? item.item_id === control.machine_id : item.kind.machine.machine_id === context.machine_id
            && !!context.session_board && item.kind.machine.board_ids[0] === context.session_board)) ?? null);
    const definition_id = computed(() => {
        if (!control.is_open) return null;
        if (!control.machine_id && context.machine_id) return context.machine_id;
        const kind = machine.value?.kind;
        return kind && typeof kind !== 'string' && 'machine' in kind ? kind.machine.machine_id : null;
    });
    const destination = computed(() => powered_target(machine.value));
    const board = computed(() => {
        if (!definition_id.value) return null;
        const target = destination.value;
        const found = context.directory ? (target ? context.directory.get(target.board_id) : null) : standalone.value;
        if (!found || found.definition.machine_id !== definition_id.value) return null;
        if (!context.session_id && found.definition.board_id !== target?.board_id) return null;
        if (context.session_id && found.session_id !== context.session_id) return null;
        return found;
    });
    const identity = computed(() => JSON.stringify([control.is_open, control.machine_id, definition_id.value, context.session_id, context.session_board, retry.value]));

    // A definition changing while the drawer stays open is just as significant as opening it.
    watch(identity, async (_, __, cleanup) => {
        let current = true;
        cleanup(() => { current = false; });
        definition.value = null;
        problem.value = '';
        staged.value = null;
        const id = definition_id.value;
        if (!id) return;
        try {
            const [installed, found] = await Promise.all([services.system.is_control_app_staged(), services.definitions.get(id)]);
            if (!current) return;
            staged.value = installed;
            if (found.is_ok) definition.value = found.value.definition;
            else problem.value = found.error.message;
        } catch (error) {
            if (current) problem.value = error instanceof Error ? error.message : 'Cannot load this interface.';
        }
    }, { immediate: true });

    // The simulation page has no workshop directory. Bind by session, even for a board created outside the room.
    watch(identity, (_, __, cleanup) => {
        standalone.value = null;
        if (context.directory || !control.is_open || !context.session_id) return;
        let current = true;
        let timer: ReturnType<typeof setTimeout> | null = null;
        cleanup(() => { current = false; if (timer !== null) clearTimeout(timer); });
        const read = async (): Promise<void> => {
            const result = await services.boards.list();
            if (!current) return;
            if (result.is_ok) standalone.value = result.value.items.find(item => item.session_id === context.session_id
                && (!context.session_board || item.definition.board_id === context.session_board)) ?? null;
            timer = setTimeout(() => { void read(); }, 3000);
        };
        void read();
    }, { immediate: true });

    const url = computed(() => {
        const target = board.value;
        if (!staged.value || !definition.value || !control.screen || !target || target.status.state !== 'running') return '';
        const endpoints = board_endpoints(target);
        if (!endpoints.ws && !endpoints.http) return '';
        return embed_url(control.screen, interface_set_for(definition.value), target, definition.value);
    });
    const frame_key = computed(() => JSON.stringify([identity.value, url.value, board.value?.session_id, board.value?.status.started_at]));
    // The embedded app only reports connection state after loading the requested interface.
    watch(frame_key, () => { link_state.value = url.value ? 'loading interface' : 'idle'; }, { immediate: true });

    watch(() => board.value?.session_id, (session, _, cleanup) => {
        held.value = null;
        if (!session) return;
        let current = true;
        let timer: ReturnType<typeof setTimeout> | null = null;
        cleanup(() => { current = false; if (timer !== null) clearTimeout(timer); });
        const read = async (): Promise<void> => {
            if (telemetry) {
                held.value = held_text(telemetry(session)?.pace ?? null);
                timer = setTimeout(() => { void read(); }, 500);
                return;
            }
            const result = await services.api.request({ method: 'GET', path: `/sessions/${encodeURIComponent(session)}/pace`, guard: is_pace_view });
            if (!current) return;
            held.value = result.is_ok ? held_text(result.value) : null;
            timer = setTimeout(() => { void read(); }, 2000);
        };
        void read();
    }, { immediate: true });

    const state_text = computed(() => {
        if (!definition_id.value) return 'machine unavailable';
        if (problem.value || staged.value === false) return 'screen unavailable';
        if (!context.session_id && !machine.value?.state.powered) return 'machine off';
        if (!board.value) return 'looking for board';
        if (board.value.status.state !== 'running') return board.value.status.state;
        if (held.value) return 'simulation held';
        if (!definition.value) return 'loading interface';
        return url.value ? link_state.value : 'no network address';
    });
    return { machine, definition, url, frame_key, staged, problem, held, link_state, state_text, retry: () => { retry.value++; } };
}
