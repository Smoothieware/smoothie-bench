// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import { placement_command } from '../workshop/group_move';
import type { PlacementProposal } from '../workshop/group_move';
import { OperationTickets } from '../workshop/action_feedback';
import { hands_off_message, reached_machines } from '../workshop/hands_off';
import { use_design_delivery } from '../workshop/design_delivery';
import type { BoardView, ShopEntry, WorkshopCommand, WorkshopSettings, Item, Location, Workshop } from '@shared-types/generated';
import { use_services } from '../services';
import type { ServiceError } from '../services/result';
import { mounted_feeders, sync_feeders } from '../workshop/feeders';
import { power_failure } from '../workshop/warning_codes';
import { board_of, session_of_machine, DEFAULT_WORKSHOP_ID, use_machine_contents } from '../workshop/machine_contents';
import { use_machine_instruments } from '../workshop/machine_instruments';
import { provision_design, provision_machine } from '../workshop/machine_provisioning';
import { session_ready } from '../workshop/session_ready';
import { take_workshop_read } from '../workshop/early_reads';

export { DEFAULT_WORKSHOP_ID };
import { bench_sound } from '../sound';
import { contact_cue, cue_for_commands, type PlacementContact } from '../sound/command_cues';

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
    const client = crypto.getRandomValues(new Uint32Array(2)).join("-");

    const items = computed<Item[]>(() => Object.values(workshop.value?.items ?? {}).filter((item): item is Item => item !== undefined));
    const visible_items = computed(() => items.value.filter(item => item.location !== 'trash'));
    const first_slot_id = computed(() => workshop.value?.slots[0]?.slot_id ?? null);
    /** Control software appears on the laptop after the first machine order and stays (plan 20 section 20.3). */
    const has_ordered_machine = computed(() => (workshop.value?.orders ?? []).some(order => order.lines.some(line => catalogue.value.find(e => e.id === line.catalogue_id)?.is_machine === true)));

    /** Identity of the latest workshop read, so an older, slower answer never replaces a newer one. */
    const reads = new OperationTickets();
    /** One ticket per item whose power is being switched: a newer switch makes an older one's board reply stale. */
    const powers = new OperationTickets();

    function next_command_id(): string {
        counter += 1;
        return `ui-${client}-${Date.now().toString(36)}-${counter}`;
    }

    /** Loads the workshop and the shop catalogue. */
    function load(): Promise<void> {
        const run = load_once();
        latest_load = run;
        return run;
    }

    /** The newest read in flight: an older read that is superseded waits for it, so a caller never continues on a revision older than the one it asked for. */
    let latest_load: Promise<void> = Promise.resolve();

    async function load_once(): Promise<void> {
        const ticket = reads.begin('workshop');
        // The first load may take the read app start began for this page (`early_reads`).
        const early = take_workshop_read(DEFAULT_WORKSHOP_ID);
        const { state, shop } = early !== null ? await early
            : await Promise.all([services.workshop.get(DEFAULT_WORKSHOP_ID), services.workshop.catalogue()]).then(([state, shop]) => ({ state, shop }));
        // A newer load started while this one was in flight: its answer is the one to keep.
        const is_current = reads.is_current(ticket);
        reads.end(ticket);
        if (!is_current) { await latest_load; return; }
        if (state.is_ok) workshop.value = state.value; else problem.value = state.error;
        if (shop.is_ok) catalogue.value = shop.value.items;
    }

    /** Sends one atomic batch; on success the state is read back (the server is the authority). */
    function send(commands: WorkshopCommand[]): Promise<{ is_ok: boolean; changed: string[] }> {
        return send_with(() => commands);
    }

    /** A queued placement may only consume the rows shown during the drag. */
    const pending = new Map<string, { kind: 'pending'; proposal: number }>();
    const is_pending = (id: string): boolean => pending.has(id);
    async function place(proposal: PlacementProposal, contact?: (event: PlacementContact) => void): Promise<{ is_ok: boolean; changed: string[] }> {
        const ids = proposal.sources.map(([id]) => id);
        if (proposal.reason || ids.some(id => pending.has(id))) return { is_ok: false, changed: [] };
        for (const id of ids) pending.set(id, { kind: 'pending', proposal: proposal.serial });
        try {
            const accepted = await send_with(() => {
                const shop = workshop.value;
                if (!shop || shop.revision !== proposal.revision || proposal.sources.some(([id, source]) => JSON.stringify(shop.items[id]?.location) !== source)) {
                    problem.value = { code: 'workshop.revision_conflict', message: 'Placement changed', details: null, is_retryable: false };
                    return null;
                }
                return [placement_command(proposal)];
            }, contact);
            if (accepted.is_ok && proposal.roots.some(([id, , target]) =>
                JSON.stringify(workshop.value?.items[id]?.location) !== JSON.stringify(target))) {
                announcement.value = { text: 'Placement adjusted to the saved position.' };
            }
            return accepted;
        } finally {
            for (const id of ids) pending.delete(id);
        }
    }

    /** Resolves once every command sent so far has been answered and the workshop reloaded. */
    async function settled(): Promise<void> {
        await queue;
    }

    /** Commands wait for the one before them, so a batch built from the current state is never stale (two quick clicks on "add" make two units). */
    const waiting = ref(0);
    const busy = computed(() => waiting.value > 0);
    let queue: Promise<unknown> = Promise.resolve();
    function send_with(build: () => WorkshopCommand[] | null, contact?: (event: PlacementContact) => void): Promise<{ is_ok: boolean; changed: string[] }> {
        return in_order(() => send_now(build, contact));
    }
    /** Runs a job after every earlier command, undo and redo has finished, so none of them overlaps another. */
    function in_order<T>(job: () => Promise<T>): Promise<T> {
        waiting.value++;
        const run = queue.then(job).finally(() => { waiting.value--; });
        queue = run.catch(() => undefined);
        return run;
    }

    async function send_now(build: () => WorkshopCommand[] | null, contact?: (event: PlacementContact) => void): Promise<{ is_ok: boolean; changed: string[] }> {
        const expected = workshop.value?.revision ?? null;
        const commands = build();
        if (commands === null) return { is_ok: false, changed: [] };
        if (await refuse_hands(reached_machines(commands, workshop.value?.items ?? {}))) return { is_ok: false, changed: [] };
        const command = next_command_id();
        const result = await services.workshop.apply(DEFAULT_WORKSHOP_ID, command, commands, expected);
        if (!result.is_ok) {
            problem.value = result.error;
            // The server may have committed even if the response was lost. Read, never replay.
            await load();
            return { is_ok: false, changed: [] };
        }
        problem.value = null;
        const cue = cue_for_commands(commands, workshop.value);
        const primary = commands[0];
        const root = primary && 'move_formation' in primary ? primary.move_formation.roots[0] : undefined;
        const move = !contact || !primary ? undefined : 'move_item' in primary ? [primary.move_item.item_id, primary.move_item.to] as const
            : root ? [root[0], root[2]] as const : undefined;
        if (cue !== null && !move) bench_sound.play(cue);
        await load();
        if (cue !== null && move) {
            const [item, destination] = move;
            const owner = workshop.value?.items[item];
            const entry = catalogue.value.find(candidate => candidate.id === owner?.catalogue_id);
            contact?.({ workshop: DEFAULT_WORKSHOP_ID, revision: result.value.revision, command, item,
                destination, cue: contact_cue(cue, entry), mass_g: entry?.mass_g ?? null });
        }
        return { is_ok: true, changed: result.value.changed };
    }

    // A committed history operation cannot be replayed. Keep hands away until
    // the affected simulator has recreated its stock from the saved workshop.
    const unsynced = new Set<string>();
    function sync_refusal(machine: Item): string | null {
        return machine.state.powered && unsynced.has(machine.item_id)
            ? `Stock on ${machine.name} is out of sync. Switch the machine off and on to reload it.` : null;
    }
    async function reconcile_history(before: Workshop | null): Promise<void> {
        for (const stock of items.value) {
            if (typeof stock.location === 'string' || !('on_machine' in stock.location)) continue;
            const old = before?.items[stock.item_id]?.state.table_placement;
            if (JSON.stringify(old) === JSON.stringify(stock.state.table_placement)) continue;
            const machine = workshop.value?.items[stock.location.on_machine.machine];
            if (!machine?.state.powered) continue;
            unsynced.add(machine.item_id);
            const session = await session_of_machine(services, machine);
            if (session) await services.api.get_state(session);
        }
    }

    /** Refuses when the spindle of any of these running machines turns; every command and undo passes here. */
    async function refuse_hands(machine_ids: string[]): Promise<boolean> {
        for (const id of machine_ids) {
            const machine = workshop.value?.items[id];
            if (!machine) continue;
            const message = sync_refusal(machine);
            if (message) {
                problem.value = { code: 'workshop.committed_sync_failed', message, is_retryable: false };
                return true;
            }
            if (!await spindle_turning(machine)) continue;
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
        contents_notes.value = [];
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
            const power_ticket = powers.begin(item_id);
            const acted = await services.boards.act(board_id, on ? 'start' : 'stop');
            const is_latest = powers.is_current(power_ticket);
            powers.end(power_ticket);
            // A newer switch of this item started while the board answered: it decides what happens next, not this reply.
            if (!is_latest) return null;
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
            if (machine !== undefined) {
                contents_notes.value = await sync_machine_contents(machine);
                if (!problem.value && board.session_id && (await services.api.get_state(board.session_id)).is_ok)
                    unsynced.delete(machine.item_id);
            }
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
    /** Capture the displayed revision before waiting behind another tab or an in-flight command. */
    function history(direction: 'undo' | 'redo'): Promise<void> {
        const displayed = workshop.value?.revision;
        return in_order(async () => {
            const revision = displayed ?? workshop.value?.revision;
            if (revision === undefined || await refuse_hands(items.value.filter(item => item.state.powered).map(item => item.item_id))) return;
            const before = workshop.value;
            const result = await services.workshop[direction](DEFAULT_WORKSHOP_ID, revision);
            await load();
            if (!result.is_ok) {
                problem.value = result.error;
                if (result.error.code === 'workshop.committed_sync_failed') await reconcile_history(before);
                return;
            }
            problem.value = null;
            bench_sound.play(direction);
            await resync_spindles();
        });
    }
    function undo(): Promise<void> { return history('undo'); }
    function redo(): Promise<void> { return history('redo'); }
    async function add_bench(side: 'left' | 'right'): Promise<void> { await send([{ add_slot: { side, spec: null } }]); }

    return { busy, place, is_pending, sync_refusal, announcement, is_plotter, designs, load_designs, order_design, save_drawing, fit_to_definition, keep_spool, settled, workshop, catalogue, problem, items, visible_items, first_slot_id, has_ordered_machine, basket, wishlist, settings, basket_count, add_to_basket, set_basket_quantity, checkout, toggle_wish, change_setting, load, follow, unfollow, send, move_item, send_with, order, unpack, unpack_all, set_power, create_workpiece, load_spool, remove_workpiece, keep_part, remove_print, is_printer, check_height, measure_stock, read_temperature, save_shape, spindle_turning, sync_spindle, contents_notes, find_board, read_position, delete_item, undo, redo, add_bench };
});
