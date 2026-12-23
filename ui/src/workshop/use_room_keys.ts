// External
import { nextTick, watch } from 'vue';
import type { Ref } from 'vue';

// Ours
import { classify_path, resolve_key, SurfaceStack } from './input_context';
import type { EscapeStep, InteractionContext, SurfaceId } from './input_context';
import type { RoomAction } from './keyboard';
import { level_above } from '../three/workshop/camera_levels';
import type { FocusLevel } from './tuning';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';

/** What the room's key handling reads and acts on; the page owns all of it. */
export interface RoomKeyHost {
    root: Ref<HTMLElement | null>;
    scene: () => WorkshopScene | null;
    scene_serial: () => number;
    keyboard_move: { moving: Ref<unknown>; handle: (event: KeyboardEvent) => boolean; cancel: () => boolean; begin: (item_id: string) => void };
    close_views: { view_machine: Ref<{ item_id: string } | null>; parcel_id: Ref<string | null>; view_key: (event: KeyboardEvent) => boolean };
    control_screen: { is_open: boolean; close: () => void };
    store: { undo: () => Promise<unknown>; redo: () => Promise<unknown> };
    flags: {
        table_id?: Ref<string | null>; menu: Ref<unknown>; is_trash_open: Ref<boolean>; is_inventory_open: Ref<boolean>; is_help_open: Ref<boolean>; is_settings_open: Ref<boolean>;
        plate_id: Ref<string | null>; is_computer_open: Ref<boolean>; pendant_id: Ref<string | null>; group: Ref<ReadonlySet<string>>; selected_id: Ref<string | null>;
        level: Ref<FocusLevel>; is_hud_shown: Ref<boolean>; is_grid_on: Ref<boolean>;
    };
    actions: {
        halt_all: () => Promise<void>; powered_count: () => number; open_menu_by_key: (id: string) => Promise<void>; select_walk: (step: 1 | -1) => void;
        click_item: (id: string) => void; delete_selected: () => Promise<void>; turn_selected: (id: string, degrees: number) => void;
        write_tag: (id: string, at: { x: number; y: number } | null) => void; use_prop: (prop: 'note') => void; go_to: (index: number) => void; go_up: () => void;
        show: (bench_index: number, level: FocusLevel) => void; bench_index: () => number; leave_view: () => void;
    };
}

/** The room's keyboard: one resolver decides who owns each key press, then exactly one owner acts. */
export function use_room_keys(host: RoomKeyHost): { on_key: (event: KeyboardEvent) => void; surfaces: SurfaceStack } {
    const { flags, actions } = host;
    /** Open surfaces in the order they opened, and the control that had focus when each did. */
    const surfaces = new SurfaceStack();
    watch([() => flags.menu.value !== null, flags.is_trash_open, flags.is_inventory_open, flags.is_help_open, flags.is_settings_open, () => flags.plate_id.value !== null],
        ([is_menu, is_trash, is_inventory, is_help, is_settings, is_plate]) => {
            const earlier = surfaces.list;
            surfaces.sync({ menu: is_menu, trash: is_trash, inventory: is_inventory, help: is_help, settings: is_settings, plate: is_plate }, document.activeElement);
            for (const id of earlier) if (!surfaces.list.includes(id)) void restore_focus_after(id, surfaces.serial_of(id));
        }, { flush: 'sync' });

    /** Gives focus back to what opened a surface, unless something else took it in the meantime. */
    async function restore_focus_after(id: SurfaceId, serial: number): Promise<void> {
        const opener = surfaces.opener_of(id);
        await nextTick();
        if (surfaces.serial_of(id) !== serial || surfaces.list.includes(id)) return;
        const active = document.activeElement;
        if (active !== null && active !== document.body && active.isConnected) return;
        if (opener !== null && opener !== document.body) { (opener as HTMLElement).focus?.(); return; }
        host.root.value?.focus();
    }

    /** The facts one key press is decided from. */
    function interaction_context(event: KeyboardEvent): InteractionContext {
        const scene = host.scene();
        const { view_machine, parcel_id } = host.close_views;
        return {
            in_progress: scene?.has_gesture === true ? 'pointer' : host.keyboard_move.moving.value !== null ? 'keyboard_move' : null,
            surfaces: surfaces.list, is_pendant_open: flags.pendant_id.value !== null,
            is_dock_open: host.control_screen.is_open && !flags.is_computer_open.value && flags.pendant_id.value === null,
            instrument: view_machine.value === null ? null : scene?.rail.held ?? null, is_laptop_open: flags.is_computer_open.value,
            view: parcel_id.value !== null ? 'parcel' : view_machine.value !== null ? 'machine' : 'room',
            group_size: flags.group.value.size, has_selection: flags.selected_id.value !== null || !!flags.table_id?.value, can_step_up: level_above(flags.level.value) !== null,
            scene_serial: host.scene_serial(), last_target: flags.selected_id.value, focus: classify_path(event.composedPath()), gesture: scene?.gesture_serial ?? 0,
        };
    }

    /** Takes the one step an Escape press leads to. */
    function run_escape(step: EscapeStep): void {
        switch (step.kind) {
            case 'cancel_pointer': host.scene()?.cancel_gesture(); break;
            case 'cancel_keyboard_move': host.keyboard_move.cancel(); break;
            case 'cancel_dial': break;
            case 'close_surface': close_surface(step.id); break;
            case 'close_pendant': flags.pendant_id.value = null; break;
            case 'close_dock': host.control_screen.close(); break;
            case 'put_down_tool': host.scene()?.rail.take(null); break;
            case 'close_laptop': flags.is_computer_open.value = false; break;
            case 'leave_view': if (!host.scene()?.instrument?.dismiss() && !host.scene()?.navigation?.back()) actions.leave_view(); break;
            case 'clear_group': flags.group.value = new Set(); break;
            case 'clear_selection': if (flags.table_id) flags.table_id.value = null; flags.selected_id.value = null; break;
            case 'step_up': actions.go_up(); break;
            case 'none': break;
        }
    }

    /** Closes one surface. */
    function close_surface(id: SurfaceId): void {
        if (id === 'menu') flags.menu.value = null;
        else if (id === 'trash') flags.is_trash_open.value = false;
        else if (id === 'inventory') flags.is_inventory_open.value = false;
        else if (id === 'help') flags.is_help_open.value = false;
        else if (id === 'settings') flags.is_settings_open.value = false;
        else flags.plate_id.value = null;
    }

    /** The room's own keys. */
    function run_room_action(action: RoomAction): void {
        const selected = flags.selected_id.value;
        switch (action.kind) {
            case 'menu': if (selected !== null) void actions.open_menu_by_key(selected); break;
            case 'move': if (selected !== null) host.keyboard_move.begin(selected); else actions.show(actions.bench_index(), 'row'); break;
            case 'next_item': actions.select_walk(1); break;
            case 'previous_item': actions.select_walk(-1); break;
            case 'activate': if (selected !== null) actions.click_item(selected); break;
            case 'delete': if (selected !== null || flags.table_id?.value) void actions.delete_selected(); break;
            case 'rotate': if (selected !== null) actions.turn_selected(selected, action.degrees); break;
            case 'undo': void host.store.undo(); break;
            case 'redo': void host.store.redo(); break;
            case 'settings': flags.is_settings_open.value = !flags.is_settings_open.value; break;
            case 'rename': if (selected !== null) actions.write_tag(selected, host.scene()?.screen_position(selected) ?? null); break;
            case 'note': actions.use_prop('note'); break;
            case 'help': flags.is_help_open.value = !flags.is_help_open.value; break;
            case 'bench': actions.go_to(actions.bench_index() + action.step); break;
            case 'level': actions.show(actions.bench_index(), action.level); break;
            case 'back': actions.go_up(); break;
            case 'hud': flags.is_hud_shown.value = !flags.is_hud_shown.value; break;
            case 'grid': flags.is_grid_on.value = host.scene()?.toggle_grid() ?? false; break;
            case 'inventory': flags.is_inventory_open.value = !flags.is_inventory_open.value; break;
            case 'halt': break;
        }
    }

    /** Asks the resolver who owns a key press, keeps its answer, and only then lets that one owner act. */
    function on_key(event: KeyboardEvent): void {
        // Inspection keys act only in a machine close-up with nothing open over it and no field focused.
        const typing = event.target instanceof Element && event.target.closest('input,textarea,select,[contenteditable]');
        if (!typing && !event.defaultPrevented && host.close_views.view_machine.value !== null && surfaces.list.length === 0
            && flags.pendant_id.value === null && !flags.is_computer_open.value && host.scene()?.rail.key(event)) { event.preventDefault(); return; }
        const outcome = resolve_key({ key: event.key, ctrl: event.ctrlKey, meta: event.metaKey, alt: event.altKey, shift: event.shiftKey, is_repeat: event.repeat, is_composing: event.isComposing, is_consumed: event.defaultPrevented }, interaction_context(event));
        if (outcome.kind === 'pass') return;
        event.preventDefault();
        if (outcome.kind === 'consume') return;
        const effect = outcome.effect;
        if (effect.kind === 'halt') { if (actions.powered_count() > 0) void actions.halt_all(); return; }
        if (effect.kind === 'keyboard_move_key') { host.keyboard_move.handle(event); return; }
        if (effect.kind === 'escape') { run_escape(effect.step); return; }
        if (effect.via_view && host.close_views.view_key(event)) return;
        if (effect.action !== null) run_room_action(effect.action);
    }

    return { on_key, surfaces };
}
