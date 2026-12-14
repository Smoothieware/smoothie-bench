// External
import { computed, ref, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import { bench_sound } from '../sound';
import type { use_workshop_store } from '../stores/workshop';
import type { RailTool } from '../three/workshop/tool_rail';
import { TOOL_WORDS } from '../three/workshop/tool_rail';
import type { ItemPart } from '../three/workshop/part_role';
import { has_lid } from '../three/workshop/laptop_lid';
import { tray_items } from '../three/workshop/machine_view';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { PlacementStep } from './placement';
import { unbox_plan } from './unbox_plan';
import type { Place } from './use_machine_fitting';

type Actions = {
    selected_id: Ref<string | null>;
    put_on_machine: (item: Item, machine_id: string, place: Place) => Promise<void>;
    take_off: (item_id: string) => Promise<void>;
    move_on_bed: (item_id: string, place: Place) => Promise<void>;
    adjust_stock: (item_id: string, step: PlacementStep) => Promise<void>;
    use_tool: (tool: RailTool, item_id: string, machine_id: string) => Promise<void>;
    say: (words: string) => void;
    halt: (machine_id: string) => void;
};

const ARROWS: Readonly<Record<string, readonly [number, number]>> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };

/** Going into things in the room: a machine's bed, a parcel being opened, a laptop's lid. */
export function use_close_views(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, actions: Actions) {
    const view_machine_id = ref<string | null>(null);
    const view_machine = computed(() => (view_machine_id.value === null ? null : store.workshop?.items[view_machine_id.value] ?? null));
    const parcel_id = ref<string | null>(null);
    const catalogue_of = (item_id: string): string => store.workshop?.items[item_id]?.catalogue_id ?? 'parcel_small';
    const unbox_prompt = computed(() => (parcel_id.value === null ? '' : unbox_plan(catalogue_of(parcel_id.value)).prompt));

    function enter_machine(item_id: string): void {
        view_machine_id.value = item_id;
        actions.selected_id.value = null;
        scene()?.enter_machine(item_id);
        bench_sound.play('view');
    }

    /** Takes up the cutter for a parcel, or opens it at once when the player turned that off. */
    function start_unbox(item_id: string | undefined): void {
        if (item_id === undefined) return;
        if (store.settings?.skip_unboxing === true) { void store.unpack(item_id); return; }
        parcel_id.value = item_id;
        actions.selected_id.value = null;
        scene()?.start_unbox(item_id, unbox_plan(catalogue_of(item_id)));
    }

    function unboxed(item_id: string): void {
        parcel_id.value = null;
        void store.unpack(item_id);
    }

    function leave_view(): void {
        view_machine_id.value = null;
        parcel_id.value = null;
        actions.selected_id.value = null;
        scene()?.leave_view();
    }

    /** True when the screen is to be used; a shut laptop opens instead, and its frame shuts it. */
    function open_laptop(item: Item, part: ItemPart): boolean {
        const room = scene();
        if (room === null || !has_lid(item.catalogue_id)) return true;
        if (room.is_lid_open(item.item_id) && part === 'core') return true;
        const is_opening = !room.is_lid_open(item.item_id);
        room.set_lid(item.item_id, is_opening);
        bench_sound.play(is_opening ? 'laptop_open' : 'laptop_close');
        return false;
    }

    /** A drop on a bed: from elsewhere it is fitted there, on the same bed it slides there. */
    async function mount(item_id: string, machine_id: string, place: Place): Promise<void> {
        const item = store.workshop?.items[item_id];
        if (item === undefined) return;
        const is_there = typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine_id;
        await (is_there ? actions.move_on_bed(item_id, place) : actions.put_on_machine(item, machine_id, place));
    }

    /** Things on the bed, then things on the tray: what N and P walk through in a machine view. */
    function walkable(machine: Item): string[] {
        const catalogue = new Map(store.catalogue.map(entry => [entry.id, entry]));
        const size = catalogue.get(machine.catalogue_id)?.size_mm;
        const fitted = store.items.filter(item => typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id);
        return [...fitted, ...(size === undefined ? [] : tray_items(store.items, catalogue, size))].map(item => item.item_id);
    }

    /** Keys in a close view; true when the key is used up here. Escape and global keys pass through. */
    function view_key(event: KeyboardEvent): boolean {
        if (event.ctrlKey || event.metaKey) return false;
        const rail = view_machine.value === null ? undefined : scene()?.rail;
        const held = rail?.held ?? null;
        if (event.key === 'Escape') {
            // Esc steps back once: the tool goes back on the rail before the view is left.
            if (held === null) return false;
            rail!.take(null);
            event.preventDefault();
            return true;
        }
        if (parcel_id.value !== null) {
            if (event.key === 'Enter') { event.preventDefault(); scene()?.finish_unbox(); }
            return true;
        }
        const machine = view_machine.value;
        if (machine === null) return false;
        const id = actions.selected_id.value;
        const item = id === null ? undefined : store.workshop?.items[id];
        const is_fitted = item !== undefined && typeof item.location !== 'string' && 'on_machine' in item.location;
        const arrow = ARROWS[event.key];
        const step_mm = event.shiftKey ? 1 : 10;
        if ((event.key === 'u' || event.key === 'U') && rail !== undefined) {
            const tool = rail.cycle(event.shiftKey ? -1 : 1);
            actions.say(tool === null ? 'Empty hand' : TOOL_WORDS[tool]);
        } else if (event.key === 'Enter' && held !== null && !(event.target instanceof HTMLButtonElement)) {
            void actions.use_tool(held, id ?? '', machine.item_id);
        } else if (event.key === 'x') {
            actions.halt(machine.item_id);
        } else if (event.key === 'n' || event.key === 'p') {
            const ids = walkable(machine);
            const at = id === null ? -1 : ids.indexOf(id);
            actions.selected_id.value = ids[(at + (event.key === 'n' ? 1 : ids.length - 1) + (at < 0 && event.key === 'p' ? 1 : 0)) % ids.length] ?? null;
        } else if (arrow !== undefined && item !== undefined && is_fitted) {
            void actions.adjust_stock(item.item_id, { kind: 'by', x_mm: arrow[0] * step_mm, y_mm: arrow[1] * step_mm, deg: 0 });
        } else if ((event.key === '[' || event.key === ']') && item !== undefined && is_fitted) {
            void actions.adjust_stock(item.item_id, { kind: 'turn', deg: (event.key === '[' ? 1 : -1) * (event.shiftKey ? 1 : 15) });
        } else if (event.key === 'Enter' && item !== undefined && !(event.target instanceof HTMLButtonElement)) {
            void (is_fitted ? actions.take_off(item.item_id) : actions.put_on_machine(item, machine.item_id, { x_mm: 0, y_mm: 0, turn_deg: 0 }));
        } else {
            return false;
        }
        event.preventDefault();
        return true;
    }

    // A machine or parcel that is gone (trashed, undone) cannot stay in view.
    watch(() => [view_machine_id.value, view_machine.value?.location, parcel_id.value === null ? null : store.workshop?.items[parcel_id.value]], () => {
        const is_gone = view_machine_id.value !== null ? view_machine.value === null || view_machine.value.location === 'trash' : parcel_id.value !== null && store.workshop?.items[parcel_id.value] === undefined;
        if (is_gone) leave_view();
    });

    return { view_machine, parcel_id, unbox_prompt, enter_machine, start_unbox, unboxed, leave_view, open_laptop, mount, view_key };
}
