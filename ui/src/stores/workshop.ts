// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import { hands_off_message, reached_machines } from '../workshop/hands_off';
import { use_design_delivery } from '../workshop/design_delivery';
import type { BoardView, ShopEntry, WorkshopCommand, WorkshopSettings, Item, Location, Workshop } from '@shared-types/generated';
import { use_services } from '../services';
import type { ServiceError } from '../services/result';
import { mounted_feeders, sync_feeders } from '../workshop/feeders';
import { power_failure } from '../workshop/warning_codes';
import { board_of, DEFAULT_WORKSHOP_ID, use_machine_contents } from '../workshop/machine_contents';
import { use_machine_instruments } from '../workshop/machine_instruments';
import { provision_design, provision_machine } from '../workshop/machine_provisioning';
import { session_ready } from '../workshop/session_ready';

export { DEFAULT_WORKSHOP_ID };
import { bench_sound } from '../sound';
import { cue_for_commands } from '../sound/command_cues';

/** Server state of the workshop and the actions that change it. Every change is a validated command batch. */
export const use_workshop_store = defineStore('workshop', () => {
    const services = use_services();
    const workshop = shallowRef<Workshop | null>(null);
    const catalogue = shallowRef<ShopEntry[]>([]);
    /** What happened to fitted stock and spools when a machine powered on (substitution notes). */
    const contents_notes = shallowRef<string[]>([]);
    /** The last refusal or failure, shown near the item; cleared by the next accepted command. */
    const problem = ref<ServiceError | null>(null);
    /** A short notice for the overlay (for example a played job that ended), or empty. */
    /** The latest message for the HUD notice; a new object each time so an identical message still shows. */
    const announcement = ref<{ text: string } | null>(null);
    let counter = 0;

    const items = computed<Item[]>(() => Object.values(workshop.value?.items ?? {}).filter((item): item is Item => item !== undefined));
    const visible_items = computed(() => items.value.filter(item => item.location !== 'trash'));
    const first_slot_id = computed(() => workshop.value?.slots[0]?.slot_id ?? null);
    /** Control software appears on the laptop after the first machine order and stays (plan 20 section 20.3). */
    const has_ordered_machine = computed(() => (workshop.value?.orders ?? []).some(order => order.lines.some(line => catalogue.value.find(e => e.id === line.catalogue_id)?.is_machine === true)));

    function next_command_id(): string {
        counter += 1;
        return `ui-${Date.now().toString(36)}-${counter}`;
    }

    /** Loads the workshop and the shop catalogue. */
    async function load(): Promise<void> {
        const [state, shop] = await Promise.all([services.workshop.get(DEFAULT_WORKSHOP_ID), services.workshop.catalogue()]);
        if (state.is_ok) workshop.value = state.value; else problem.value = state.error;
        if (shop.is_ok) catalogue.value = shop.value.items;
    }

    /** Sends one atomic batch; on success the state is read back (the server is the authority). */
    function send(commands: WorkshopCommand[]): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => commands);
    }

    /** Resolves once every command sent so far has been answered and the workshop reloaded. */
    async function settled(): Promise<void> {
        await queue;
    }

    /** Commands wait for the one before them, so a batch built from the current state is never stale (two quick clicks on "add" make two units). */
    let queue: Promise<unknown> = Promise.resolve();
    function send_with(build: () => WorkshopCommand[] | null): Promise<{ is_ok: boolean; changed: string[] }> {
        const run = queue.then(() => send_now(build));
        queue = run.catch(() => undefined);
        return run;
    }

    async function send_now(build: () => WorkshopCommand[] | null): Promise<{ is_ok: boolean; changed: string[] }> {
        const commands = build();
        if (commands === null) return { is_ok: false, changed: [] };
        if (await refuse_hands(reached_machines(commands, workshop.value?.items ?? {}))) return { is_ok: false, changed: [] };
        const result = await services.workshop.apply(DEFAULT_WORKSHOP_ID, next_command_id(), commands, workshop.value?.revision ?? null);
        if (!result.is_ok) {
            problem.value = result.error;
            if (result.error.code === 'workshop.revision_conflict') await load();
            return { is_ok: false, changed: [] };
        }
        problem.value = null;
        const cue = cue_for_commands(commands, workshop.value);
        if (cue !== null) bench_sound.play(cue);
        await load();
        return { is_ok: true, changed: result.value.changed };
    }

    /** Refuses when the spindle of any of these running machines turns; every command and undo passes here. */
    async function refuse_hands(machine_ids: string[]): Promise<boolean> {
        for (const id of machine_ids) {
            const machine = workshop.value?.items[id];
            if (machine === undefined || !await spindle_turning(machine)) continue;
            problem.value = { code: 'WKS_SPINDLE_RUNNING', message: hands_off_message(machine.name), details: null, is_retryable: false };
            return true;
        }
        return false;
    }

    /** Moves an item; a refusal leaves it where it was and sets `problem`. */
    function move_item(item_id: string, to: Location): Promise<{ is_ok: boolean; changed: string[] }> {
        return send([{ move_item: { item_id, to } }]);
    }

    const basket = computed(() => workshop.value?.basket ?? []);
    const wishlist = computed(() => workshop.value?.wishlist ?? []);
    const settings = computed(() => workshop.value?.settings ?? null);
    const basket_count = computed(() => basket.value.reduce((sum, line) => sum + line.quantity, 0));

    /** Adds one unit of an entry to the shared basket. */
    function add_to_basket(catalogue_id: string): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => {
            const lines = basket.value.map(line => ({ ...line }));
            const found = lines.find(line => line.catalogue_id === catalogue_id);
            if (found === undefined) lines.push({ catalogue_id, quantity: 1 }); else found.quantity = Math.min(99, found.quantity + 1);
            return [{ set_basket: { lines } }];
        });
    }
    /** Sets the units of a basket line; zero removes it. */
    function set_basket_quantity(catalogue_id: string, quantity: number): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => {
            const lines = basket.value.filter(line => line.catalogue_id !== catalogue_id || quantity > 0).map(line => (line.catalogue_id === catalogue_id ? { ...line, quantity: Math.min(99, quantity) } : { ...line }));
            // A line that is not in the basket yet is added (re-ordering a past order does this).
            if (quantity > 0 && !lines.some(line => line.catalogue_id === catalogue_id)) lines.push({ catalogue_id, quantity: Math.min(99, quantity) });
            return [{ set_basket: { lines } }];
        });
    }
    /** Orders the whole basket as one parcel and empties it, in one atomic batch. */
    function checkout(slot_id: string | null = null): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => (basket.value.length === 0 ? null : [{ place_order: { lines: basket.value.map(line => ({ ...line })), slot_id } }, { set_basket: { lines: [] } }]));
    }
    /** Adds or removes an entry on the saved wishlist. */
    function toggle_wish(catalogue_id: string): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => {
            const ids = wishlist.value.includes(catalogue_id) ? wishlist.value.filter(id => id !== catalogue_id) : [...wishlist.value, catalogue_id];
            return [{ set_wishlist: { ids } }];
        });
    }
    /** Changes one workshop setting. */
    function change_setting<K extends keyof WorkshopSettings>(key: K, value: WorkshopSettings[K]): Promise<{ is_ok: boolean; changed: string[] }> {
        // Built when its turn comes, so a second quick change does not undo the first.
        return send_with(() => (settings.value === null ? null : [{ set_settings: { settings: { ...settings.value, [key]: value } } }]));
    }

    /** Orders catalogue items; a sealed parcel appears on the first bench. */
    function order(catalogue_id: string, quantity: number): Promise<{ is_ok: boolean; changed: string[] }> {
        return send([{ place_order: { lines: [{ catalogue_id, quantity }], slot_id: null } }]);
    }

    const { designs, load_designs, order_design } = use_design_delivery(services, items, problem, describe, send);

    /** Opens a parcel; machines in it get a definition and a board (plan 20 section 20.5). */
    async function unpack(item_id: string): Promise<void> {
        const opened = await send([{ unpack_parcel: { item_id } }]);
        if (!opened.is_ok) return;
        for (const id of opened.changed) {
            const item = workshop.value?.items[id];
            if (item === undefined || typeof item.kind === 'string' || !('machine' in item.kind) || item.kind.machine.board_ids.length > 0) continue;
            const designed = item.kind.machine.machine_id;
            const made = designed === null
                ? await provision_machine(services, item, catalogue.value.find(entry => entry.id === item.catalogue_id)?.machine?.template)
                : await provision_design(services, item, designed);
            if (!made.is_ok) { problem.value = made.error; continue; }
            await send([{ attach_machine: { item_id: id, machine_id: made.value.machine_id, board_ids: made.value.board_ids } }]);
        }
    }

    /** Opens several parcels one after the other; the first refusal stays on screen even when later ones open. */
    async function unpack_all(item_ids: readonly string[]): Promise<void> {
        let first_refusal: ServiceError | null = null;
        for (const item_id of item_ids) {
            await unpack(item_id);
            first_refusal ??= problem.value;
        }
        if (first_refusal !== null) problem.value = first_refusal;
    }

    const access = { services, items, catalogue, problem, send };
    const { is_printer, create_workpiece, remove_print, sync_spindle, sync_machine_contents, remove_workpiece, keep_part, keep_parts_on, load_spool, keep_spool } = use_machine_contents(access);
    const { fit_to_definition, save_drawing, read_position, check_height, measure_stock, read_temperature, save_shape, spindle_turning } = use_machine_instruments(access);
    const find_board = (board_id: string): Promise<BoardView | null> => board_of(services, board_id);

    /** Whether a machine places parts, and whether one draws with a pen. */
    /** Whether a machine draws with a pen. */
    function is_pick_and_place(machine: Item): boolean { return catalogue.value.find(entry => entry.id === machine.catalogue_id)?.tags.includes('pick and place') ?? false; }
    function is_plotter(machine: Item): boolean {
        return catalogue.value.find(entry => entry.id === machine.catalogue_id)?.tags.includes('plotter') === true;
    }

    /** A readable form of a failure: its message, or its code when the message is empty. */
    function describe(error: ServiceError): ServiceError {
        return error.message.trim() === '' ? { ...error, message: `Failed: ${error.code}` } : error;
    }

    /** Switches an item on or off; a machine's board follows. A board that fails to start leaves the item off. */
    async function set_power(item_id: string, on: boolean): Promise<BoardView | null> {
        const item = workshop.value?.items[item_id];
        const board_id = item !== undefined && typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.board_ids[0] : undefined;
        if (!on && item !== undefined && !await keep_parts_on(item)) return null;
        if (on) {
            if (item !== undefined && !await write_feeders(item)) return null;
            const accepted = await send([{ set_power: { item_id, on } }]);
            if (!accepted.is_ok) return null;
        }
        let board: BoardView | null = null;
        let is_failed = false;
        if (board_id !== undefined) {
            const acted = await services.boards.act(board_id, on ? 'start' : 'stop');
            if (acted.is_ok) board = acted.value; else { problem.value = describe(power_failure(acted.error, item?.name ?? board_id)); is_failed = true; }
        }
        if (!on || is_failed) {
            const saved = problem.value;
            await send([{ set_power: { item_id, on: false } }]);
            if (is_failed) problem.value = saved;
        }
        if (on && !is_failed && board !== null) {
            const machine = workshop.value?.items[item_id];
            if (board.session_id !== undefined && board.session_id !== null) await session_ready(services, board.session_id);
            if (machine !== undefined) contents_notes.value = await sync_machine_contents(machine);
        }
        return is_failed ? null : board;
    }

    /** The lanes of a pick and place machine reach its definition before the simulator reads it. */
    async function write_feeders(machine: Item): Promise<boolean> {
        if (!is_pick_and_place(machine)) return true;
        const written = await sync_feeders(services, machine, mounted_feeders(machine.item_id, items.value, feeder => feeder.name.includes('Tray')));
        if (!written.is_ok) problem.value = describe(written.error);
        return written.is_ok;
    }

    let unsubscribe: (() => void) | null = null;
    /** Follows the server: another tab or program changed the workshop, so read it again. Safe to call twice. */
    function follow(): void {
        if (unsubscribe !== null) return;
        unsubscribe = services.ws.subscribe({ kind: 'workshop', workshop_id: DEFAULT_WORKSHOP_ID }, {
            on_workshop_changed: (_id, revision) => {
                if (revision !== workshop.value?.revision) void load();
            },
        });
    }
    /** Stops following. */
    function unfollow(): void {
        unsubscribe?.();
        unsubscribe = null;
    }


    async function delete_item(item_id: string): Promise<void> { await send([{ delete_item: { item_id } }]); }
    /** History can move a tool on or off a running machine, so every powered spindle is brought up to date. */
    async function resync_spindles(): Promise<void> {
        for (const item of items.value) if (item.state.powered && typeof item.kind !== 'string' && 'machine' in item.kind) await sync_spindle(item);
    }
    async function undo(): Promise<void> {
        if (await refuse_hands(items.value.filter(item => item.state.powered).map(item => item.item_id))) return;
        const result = await services.workshop.undo(DEFAULT_WORKSHOP_ID);
        if (!result.is_ok) { problem.value = result.error; return; }
        problem.value = null;
        bench_sound.play('undo');
        await load();
        await resync_spindles();
    }
    async function redo(): Promise<void> {
        if (await refuse_hands(items.value.filter(item => item.state.powered).map(item => item.item_id))) return;
        const result = await services.workshop.redo(DEFAULT_WORKSHOP_ID);
        if (!result.is_ok) { problem.value = result.error; return; }
        problem.value = null;
        bench_sound.play('redo');
        await load();
        await resync_spindles();
    }
    async function add_bench(side: 'left' | 'right'): Promise<void> { await send([{ add_slot: { side, spec: null } }]); }

    return { announcement, is_plotter, designs, load_designs, order_design, save_drawing, fit_to_definition, keep_spool, settled, workshop, catalogue, problem, items, visible_items, first_slot_id, has_ordered_machine, basket, wishlist, settings, basket_count, add_to_basket, set_basket_quantity, checkout, toggle_wish, change_setting, load, follow, unfollow, send, move_item, send_with, order, unpack, unpack_all, set_power, create_workpiece, load_spool, remove_workpiece, keep_part, remove_print, is_printer, check_height, measure_stock, read_temperature, save_shape, spindle_turning, sync_spindle, contents_notes, find_board, read_position, delete_item, undo, redo, add_bench };
});
