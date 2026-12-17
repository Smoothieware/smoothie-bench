// External
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import type { BoardView, MachineDefinition } from '@shared-types/generated';
import { use_services } from '../services';
import { use_workshop_store } from '../stores/workshop';
import { CONTROL_SCREENS, embed_url, interface_set_for } from './control_screen';
import { powered_target } from './links';
import { clear_panel_frame, set_panel_frame } from './panel_frames';


export interface PanelRunner { item_id: string; url: string; width: number; height: number }

/**
 * A hidden smoothie-control page per powered machine, connected to that machine's board, whose pictures the 3D panel
 * shows. `directory` maps board ids to the running boards.
 */
export function use_panel_runners(directory: () => ReadonlyMap<string, BoardView> | undefined, focused: () => string | undefined) {
    const store = use_workshop_store();
    const services = use_services();
    const staged = ref(false);
    const definitions = shallowRef<ReadonlyMap<string, MachineDefinition>>(new Map());
    const requested = new Set<string>();
    const owners = new Map<MessageEventSource, string>();
    const screen = CONTROL_SCREENS[0]!;

    void services.system.is_control_app_staged().then(value => { staged.value = value; }, () => undefined);

    const wanted = computed(() => store.items.filter(item => item.location !== 'trash' && powered_target(item) !== null));
    watch(wanted, items => {
        for (const item of items) {
            const kind = item.kind;
            if (typeof kind === 'string' || !('machine' in kind) || !kind.machine.machine_id || requested.has(kind.machine.machine_id)) continue;
            const id = kind.machine.machine_id;
            requested.add(id);
            void services.definitions.get(id).then(found => {
                if (found.is_ok) definitions.value = new Map(definitions.value).set(id, found.value.definition);
            }, () => { requested.delete(id); });
        }
    }, { immediate: true });

    const runners = computed<PanelRunner[]>(() => {
        const boards = directory();
        if (!staged.value || boards === undefined) return [];
        const list: PanelRunner[] = [];
        for (const item of wanted.value) {
            // Only the machine being looked at runs a live screen: every runner is one more connection to a (possibly slow) board.
            if (item.item_id !== focused()) continue;
            const target = powered_target(item);
            const kind = item.kind;
            if (target === null || typeof kind === 'string' || !('machine' in kind) || !kind.machine.machine_id) continue;
            const board = boards.get(target.board_id);
            const definition = definitions.value.get(kind.machine.machine_id);
            if (board === undefined || definition === undefined || board.status.state !== 'running') continue;
            const url = embed_url(screen, interface_set_for(definition), board, definition);
            if (url.includes('ws=') || url.includes('http=')) list.push({ item_id: item.item_id, url: `${url}&snapshot=1`, width: screen.width, height: screen.height });
        }
        return list;
    });
    watch(runners, (now, before) => {
        const kept = new Set(now.map(runner => runner.item_id));
        for (const runner of before ?? []) if (!kept.has(runner.item_id)) clear_panel_frame(runner.item_id);
    });

    /** The runner frame that sent a message, remembered so its pictures reach the right machine. */
    function on_message(event: MessageEvent, frames: readonly HTMLIFrameElement[]): void {
        if (event.origin !== window.location.origin || event.source === null) return;
        const data = event.data as { type?: unknown; bitmap?: unknown };
        if (data?.type !== 'control.frame' || !(data.bitmap instanceof ImageBitmap)) return;
        let owner = owners.get(event.source);
        if (owner === undefined) {
            const frame = frames.find(one => one.contentWindow === event.source);
            owner = frame?.dataset.item;
            if (owner === undefined) { data.bitmap.close(); return; }
            owners.set(event.source, owner);
        }
        set_panel_frame(owner, data.bitmap);
    }
    onBeforeUnmount(() => { for (const owner of new Set(owners.values())) clear_panel_frame(owner); owners.clear(); });
    return { runners, on_message, forget: () => owners.clear() };
}
