// External
import { computed, ref, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import { destinations } from './machine_destinations';
import { bench_sound } from '../sound';
import type { use_workshop_store } from '../stores/workshop';
import type { RailTool } from '../three/workshop/tool_rail';
import { TOOL_WORDS } from '../three/workshop/tool_rail';
import type { ItemPart } from '../three/workshop/part_role';
import { has_lid } from '../three/workshop/laptop_lid';
import { machine_tray } from '../three/workshop/machine_view';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { PlacementStep } from './placement';
import { unbox_plan } from './unbox_plan';
import type { Place } from './use_machine_fitting';

type Actions = {
    prepare: (id: string, bench: number) => void;
    selected_id: Ref<string | null>;
    use_pendant: (item: Item) => void;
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
    const unbox_prompt = computed(() => (parcel_id.value === null ? '' : store.settings?.skip_unboxing ? 'Click the box to open it.' : unbox_plan(catalogue_of(parcel_id.value)).prompt));

    /** Re-resolve on activation. Removing a destination never switches to a different machine. */
    function choices() {
        return store.workshop ? destinations(store.workshop, id => scene()?.drawn(id) === true) : [];
    }

    /** The neighbours wrap around the workshop in bench order. */
    const neighbours = computed(() => {
        const list = choices();
        const index = list.findIndex(choice => choice.id === view_machine_id.value);
        if (index < 0 || list.length < 2) return {};
        return { previous: list[(index + list.length - 1) % list.length], next: list[(index + 1) % list.length] };
    });

    function enter_machine(item_id: string): void {
        const choice = choices().find(entry => entry.id === item_id);
        if (!choice) return;
        actions.prepare(item_id, choice.bench);
        parcel_id.value = null;
        view_machine_id.value = item_id;
        actions.selected_id.value = null;
        scene()?.enter_machine(item_id);
        bench_sound.play('view');
    }

    /** Takes up the cutter for a parcel, or opens it at once when the player turned that off. */
    function start_unbox(item_id: string | undefined, source: 'click' | 'delivery' = 'click'): void {
        if (item_id === undefined) return;
        if (source === 'click' && store.settings?.skip_unboxing === true) { void store.unpack(item_id); return; }
        view_machine_id.value = null;
        parcel_id.value = item_id;
        actions.selected_id.value = null;
        scene()?.start_unbox(item_id, store.settings?.skip_unboxing ? null : unbox_plan(catalogue_of(item_id)));
    }

    /** Resolves true when the parcel is still sealed afterwards (the bench refused to unpack it). */
    async function unboxed(item_id: string): Promise<boolean> {
        parcel_id.value = null;
        await store.unpack(item_id);
        const parcel = store.workshop?.items[item_id];
        return parcel !== undefined && parcel.kind === 'parcel' && parcel.state.sealed;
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
        if (room.is_lid_open(item.item_id) && part === 'core') return room.can_use_lid(item.item_id);
        const is_opening = !room.is_lid_open(item.item_id);
        room.set_lid(item.item_id, is_opening);
        return false;
    }

    /** A drop on a bed: from elsewhere it is fitted there, on the same bed it slides there. */
    async function mount(item_id: string, machine_id: string, place: Place): Promise<void> {
        const item = store.workshop?.items[item_id];
        if (item === undefined) return;
        // Only what lies on the work area slides there; a tool in the collet or the rack is fitted afresh where it is put.
        const at = typeof item.location !== 'string' && 'on_machine' in item.location ? item.location.on_machine : undefined;
        const slides = at?.machine === machine_id && typeof at.mount === 'object' && 'work_area' in at.mount && place.slot === undefined
            && !store.catalogue.some(entry => entry.id === item.catalogue_id && entry.tags.includes('tool_setter'));
        await (slides ? actions.move_on_bed(item_id, place) : actions.put_on_machine(item, machine_id, place));
    }

    /** Things on the bed, then things on the tray: what N and P walk through in a machine view. */
    function walkable(machine: Item): string[] {
        const catalogue = new Map(store.catalogue.map(entry => [entry.id, entry]));
        const tray = store.workshop ? machine_tray(store.workshop, machine.item_id, catalogue) : [];
        const fitted = store.items.filter(item => typeof item.location !== 'string' && 'on_machine' in item.location && item.location.on_machine.machine === machine.item_id);
        return [...fitted, ...tray].map(item => item.item_id);
    }

    /** Keys in a close view; true when the key is used up here. Escape belongs to the page's single Escape chain, and global keys pass through. */
    function view_key(event: KeyboardEvent): boolean {
        if (event.ctrlKey || event.metaKey) return false;
        const rail = view_machine.value === null ? undefined : scene()?.rail;
        const held = rail?.held ?? null;
        if (parcel_id.value !== null) {
            if (event.key === 'Enter') { event.preventDefault(); scene()?.finish_unbox(); }
            return true;
        }
        const machine = view_machine.value;
        if (machine === null) return false;
        const navigation = scene()?.navigation;
        // Held tools leave these keys alone (they use arrows, Enter, Space and B), so the part can be turned while it is inspected.
        if (navigation && !scene()?.has_gesture && !event.altKey && ['+', '=', '-', 'j', 'k', 'l', 'i'].includes(event.key.toLowerCase())) {
            event.preventDefault();
            const key = event.key.toLowerCase();
            const dx = key === 'j' ? -20 : key === 'l' ? 20 : 0;
            const dy = key === 'i' ? -20 : key === 'k' ? 20 : 0;
            if (!dx && !dy) navigation.zoom_step(key === '-' ? 100 : -100);
            else if (event.shiftKey) navigation.pan(dx, dy);
            else navigation.drag(dx, dy);
            navigation.flush();
            return true;
        }
        if (!held && event.key.toLowerCase() === 'd') {
            scene()?.inspection.cycle(event.shiftKey ? -1 : 1);
            actions.say(scene()?.inspection.label ?? 'No component selected');
            return true;
        }
        if (!held && event.key === 'Enter' && scene()?.inspection.label && !(event.target instanceof HTMLButtonElement)) {
            rail?.camera_action('focus');
            return true;
        }
        if (event.key === 'PageUp' || event.key === 'PageDown' || event.key.toLowerCase() === 'f') {
            if (held || scene()?.has_gesture || event.repeat) return true;
            if (event.key.toLowerCase() === 'f') rail?.camera_action('follow');
            else {
                const choice = event.key === 'PageUp' ? neighbours.value.previous : neighbours.value.next;
                if (choice) enter_machine(choice.id);
            }
            return true;
        }
        if (event.key === 'Home' && !event.altKey) {
            event.preventDefault();
            scene()?.reset_view();
            return true;
        }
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
            scene()?.inspection.clear(true);
            const ids = walkable(machine);
            const at = id === null ? -1 : ids.indexOf(id);
            actions.selected_id.value = ids[(at + (event.key === 'n' ? 1 : ids.length - 1) + (at < 0 && event.key === 'p' ? 1 : 0)) % ids.length] ?? null;
        } else if (arrow && !is_fitted || (event.key === '[' || event.key === ']') && !is_fitted) {
            return true;
        } else if (arrow !== undefined && item !== undefined && is_fitted) {
            void actions.adjust_stock(item.item_id, { kind: 'by', x_mm: arrow[0] * step_mm, y_mm: arrow[1] * step_mm, deg: 0 });
        } else if ((event.key === '[' || event.key === ']') && item !== undefined && is_fitted) {
            void actions.adjust_stock(item.item_id, { kind: 'turn', deg: (event.key === '[' ? 1 : -1) * (event.shiftKey ? 1 : 15) });
        } else if (event.key === 'Enter' && item !== undefined && !(event.target instanceof HTMLButtonElement)) {
            if (item.kind === 'pendant') actions.use_pendant(item);
            else void (is_fitted ? actions.take_off(item.item_id) : actions.put_on_machine(item, machine.item_id, { x_mm: 0, y_mm: 0, turn_deg: 0 }));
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

    return { neighbours, view_machine, parcel_id, unbox_prompt, enter_machine, start_unbox, unboxed, leave_view, open_laptop, mount, view_key };
}
