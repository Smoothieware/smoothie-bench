// External
import { onBeforeUnmount, shallowRef, watch } from 'vue';

// Ours
import type { BoardView, Item } from '@shared-types/generated';
import { bench_sound } from '../sound';
import { provide_room_telemetry } from './room_telemetry';
import { provide_machine_readings } from './machine_readings';
import { monitor_row, provide_machine_monitor } from './machine_monitor';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { use_workshop_store } from '../stores/workshop';
import type { MachineAccess } from './machine_contents';
import { use_room_workpiece } from './use_room_workpiece';
import { powered_target } from './links';
import { MotionSchedule } from './motion_schedule';
import type { MotionOutcome } from './motion_schedule';
import { component_lines, describe_lines } from './component_reading';
import { MachineDefinitionLoader } from './machine_definitions';
import { DexieMachineDefinitionStore } from '../persistence/machine_definition_store';

const FLEET_REFRESH_MS = 5000;

/** One snapshot feeds motion, effects, sound and the surface viewer. Slow exports never hold the animation loop. */
export function use_machine_motion(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, services: MachineAccess['services']) {
    const parts = use_room_workpiece(store, scene, services);
    const directory = shallowRef<ReadonlyMap<string, BoardView>>(new Map());
    /** Per machine item, the definition text its room model was built from. */
    const defined = new Map<string, string>();
    const revisions = new Map<string, number>();
    const request = new AbortController();
    const { signal } = request;
    /** Definitions are loaded ahead of the snapshot schedule, all at once, from the browser's copy and then the server. */
    const loader = new MachineDefinitionLoader({
        read_server: machine_id => services.api.get_machine(machine_id, signal), store: new DexieMachineDefinitionStore(), now: () => performance.now(),
        on_failure: (machine_id, message) => {
            const viewed = scene()?.view?.item_id;
            const item = viewed === undefined ? undefined : store.workshop?.items[viewed];
            if (!signal.aborted && item !== undefined && machine_id_of(item) === machine_id) store.announcement = { text: message };
        },
    });

    /** The machines of the workshop that are not in the bin. */
    function machine_items(): Item[] {
        return store.items.filter(item => item.location !== 'trash' && machine_id_of(item) !== null);
    }

    /** Builds the room model of every machine whose known definition differs from the one its model was built from. */
    function apply_definitions(room: WorkshopScene): void {
        for (const item of machine_items()) {
            const machine_id = machine_id_of(item);
            const known = machine_id === null ? undefined : loader.peek(machine_id);
            if (known === undefined || (defined.get(item.item_id) === known.text && room.models.has(item.item_id))) continue;
            parts.drop(item.item_id);
            room.define_machine(item.item_id, known.definition);
            defined.set(item.item_id, known.text);
        }
    }
    // Requested as soon as the workshop is known, before the room exists; applied the moment each one arrives.
    const stop_prefetch = watch(() => store.workshop, () => { loader.request_all(machine_items().map(item => machine_id_of(item)!)); }, { immediate: true });
    const stop_listening = loader.subscribe(() => {
        const room = scene();
        if (room !== null && !signal.aborted && !document.hidden) apply_definitions(room);
    });
    let active = '';
    let refresh_at = 0;
    const telemetry = provide_room_telemetry();
    const readings = provide_machine_readings();
    const monitor = provide_machine_monitor();

    /** Evaluates the shared reading of one machine and shows it on its tower. */
    function publish(room: WorkshopScene, item: Item): void {
        const target = powered_target(item);
        const session = session_of(item);
        const binding = target && session ? { item_id: item.item_id, board_id: target.board_id, session_id: session } : null;
        const caution = item.state.warning ?? null;
        const reading = readings.evaluate(item.item_id, binding, {
            is_powered: item.state.powered, is_power_requested: item.state.powered, caution: caution === '' ? null : caution,
        });
        const { snapshot, report } = readings.live(item.item_id, binding);
        monitor.publish(monitor_row({
            item, workshop: store.workshop, reading, report, board_id: target?.board_id ?? null,
            board: target ? directory.value.get(target.board_id) ?? null : null,
            snapshot: snapshot === null ? null : { value: snapshot.value, at_ms: Date.now() - snapshot.age_ms },
        }));
        room.set_phase(item.item_id, reading.phase);
        room.set_dial_reading(item.item_id, reading.feed_override.is_available ? reading.feed_override.percent : null);
    }
    const reading = new Map<string, { request: AbortController; session: string | null }>();
    const schedule = new MotionSchedule(() => performance.now());
    /** Dev-only counters; the page reads them from the console while testing. */
    const counters = { started: 0, finished: 0 };
    let fetching = false;

    let lookup = 0;
    /** One directory for motion, the laptop, the pendant and the selected machine. */
    async function refresh_boards(): Promise<void> {
        const version = ++lookup;
        await store.settled();
        if (version !== lookup || signal.aborted) return;
        const result = await services.boards.list();
        if (version !== lookup || signal.aborted) return;
        monitor.note_directory(result.is_ok);
        if (!result.is_ok) return;
        directory.value = new Map(result.value.items.map(board => [board.definition.board_id, board]));
    }

    /** Power changes trigger a fresh directory read. A starting machine gets a quicker second look. */
    async function fleet(ids: string[]): Promise<void> {
        const key = JSON.stringify(ids);
        if (key === active && performance.now() < refresh_at) return;
        active = key;
        refresh_at = performance.now() + FLEET_REFRESH_MS;
        if (!ids.length) { lookup++; directory.value = new Map(); return; }
        if (fetching) { refresh_at = 0; return; }
        fetching = true;
        try {
            await refresh_boards();
            if (ids.some(id => !directory.value.get(id)?.session_id)) refresh_at = performance.now() + 1000;
        } finally {
            fetching = false;
        }
    }

    /** Look up the current session, including after any await that could outlive a power transition. */
    function session_of(item: Item | undefined): string | null {
        if (!item || item.location === 'trash') return null;
        const target = powered_target(item);
        if (!target) return null;
        const board = directory.value.get(target.board_id);
        return board?.status.state === 'running' ? board.session_id : null;
    }

    /** Fetching an individual machine does not hold up the others or the next directory refresh. */
    async function read(item: Item, context: { room: WorkshopScene; signal: AbortSignal }): Promise<MotionOutcome> {
        const { room, signal } = context;
        if (typeof item.kind === 'string' || !('machine' in item.kind)) return 'invalid';
        const id = item.item_id;
        const machine_id = item.kind.machine.machine_id;
        const valid = (): boolean => {
            const current = store.workshop?.items[id];
            return !signal.aborted && !document.hidden && scene() === room && !!current && current.location !== 'trash'
                && typeof current.kind !== 'string' && 'machine' in current.kind && current.kind.machine.machine_id === machine_id;
        };
        // Never feed a snapshot to a model built from another definition (or none yet): the joint layout may differ.
        const known = machine_id === null ? undefined : loader.peek(machine_id);
        if (machine_id !== null && (known === undefined || defined.get(id) !== known.text || !room.models.has(id))) return 'ok';
        const session = session_of(store.workshop?.items[id]);
        if (!session) return 'ok';
        const state = await services.api.get_state(session, signal);
        if (!valid() || session !== session_of(store.workshop?.items[id])) return 'aborted';
        if (!state.is_ok) {
            telemetry.drop(id);
            refresh_at = Math.min(refresh_at, performance.now() + 1000);
            return 'transport';
        }
        const revision = state.value.session.machine_revision;
        if (revision !== null && machine_id) {
            const previous = revisions.get(id);
            revisions.set(id, revision);
            if (previous !== undefined && previous !== revision) {
                // Do not feed a changed joint layout to the old model: read the definition again first.
                loader.invalidate(machine_id);
                defined.delete(id);
                parts.drop(id);
                void loader.request(machine_id);
                return 'ok';
            }
        }
        const observation = { machine: id, session, snapshot: state.value };
        room.navigation?.tracking.accept(room.models, id, session, state.value);
        telemetry.record(id, observation);
        readings.observe_snapshot(id, session, state.value);
        parts.update(observation);
        const current = store.workshop?.items[id];
        if (current) publish(room, current);
        const machine = state.value.machine;
        if (!machine) { if (room.models.set_peripherals(id, [], false)) room.wake(); return 'ok'; }
        room.models.set_paused(id, state.value.session.is_paused);
        const spindle = (machine.peripherals ?? []).find(one => (one.spindle ?? null) !== null);
        room.set_spindle_text(id, spindle === undefined ? null : describe_lines(component_lines({ kind: 'spindle', peripheral_id: spindle.peripheral_id }, machine, null)));
        const changed = room.models.set_joints(id, machine.joint_values);
        const struck = room.models.impact(id, machine);
        if (room.models.set_peripherals(id, machine.peripherals ?? [], true, machine.sim_time_us) || changed || struck) room.wake();
        return 'ok';
    }

    /** Report unexpected transport failures through the existing workshop announcement. */
    function failed(error: unknown): void {
        if (!signal.aborted) store.announcement = { text: error instanceof Error ? error.message : 'Machine display unavailable.' };
    }

    /** Round-robin starts bound request bursts without giving the first bench permanent priority. */
    function tick(): void {
        if (document.hidden) {
            for (const { request } of reading.values()) request.abort();
            schedule.suspend();
            reading.clear();
            telemetry.clear();
            bench_sound.set_loops([]);
            return;
        }
        const room = scene();
        if (!room || signal.aborted) return;
        const items = store.items.filter(item => item.location !== 'trash' && typeof item.kind !== 'string' && 'machine' in item.kind);
        const sessions = new Map<string, string>();
        const boards: string[] = [];
        const pending: Item[] = [];
        for (const item of items) {
            const id = item.item_id;
            const target = powered_target(item);
            if (target) boards.push(target.board_id);
            const session = session_of(item);
            if (session) {
                sessions.set(id, session);
                // No reply for this long: the lamp and the monitor must not go on showing the last one.
                if (monitor.is_silent(id)) publish(room, item);
            } else { if (room.models.set_peripherals(id, [], false)) room.wake(); publish(room, item); }
            if (session) pending.push(item);
        }
        loader.request_all(items.flatMap(item => machine_id_of(item) ?? []));
        apply_definitions(room);
        room.navigation?.tracking.reconcile(sessions);
        parts.reconcile(sessions);
        const present = new Set(items.map(item => item.item_id));
        monitor.keep(present);
        for (const [id, job] of reading) {
            if (present.has(id) && job.session === (sessions.get(id) ?? null)) continue;
            job.request.abort();
            reading.delete(id);
        }
        for (const id of revisions.keys()) if (!present.has(id)) revisions.delete(id);
        for (const id of defined.keys()) {
            if (present.has(id)) continue;
            room.models.forget(id);
            defined.delete(id);
        }
        bench_sound.set_loops(telemetry.mix(sessions));
        void fleet(boards).catch(failed);
        schedule.reconcile(pending.map(item => ({ id: item.item_id, binding: sessions.get(item.item_id) ?? '' })));
        const { start, abort } = schedule.plan(room.view?.item_id ?? null);
        for (const ticket of abort) reading.get(ticket.id)?.request.abort();
        const by_id = new Map(pending.map(item => [item.item_id, item]));
        for (const ticket of start) {
            const item = by_id.get(ticket.id);
            if (!item) { schedule.finish(ticket, 'aborted'); continue; }
            const id = ticket.id;
            const job = { request: new AbortController(), session: sessions.get(id) ?? null };
            reading.set(id, job);
            counters.started++;
            let outcome: MotionOutcome = 'transport';
            void read(item, { room, signal: job.request.signal }).then(result => { outcome = result; }, error => {
                outcome = job.request.signal.aborted ? 'aborted' : 'transport';
                if (!job.request.signal.aborted) failed(error);
            }).finally(() => {
                counters.finished++;
                if (reading.get(id) === job) reading.delete(id);
                schedule.finish(ticket, outcome);
            });
        }
    }
    /** Coming back to a hidden tab reads every machine once, within the capacity limit, never a burst of missed ticks. */
    function on_visibility(): void {
        if (!document.hidden) schedule.resume();
        tick();
    }
    const timer = window.setInterval(tick, 250);
    document.addEventListener('visibilitychange', on_visibility);
    onBeforeUnmount(() => {
        request.abort();
        stop_prefetch();
        stop_listening();
        for (const job of reading.values()) job.request.abort();
        reading.clear();
        window.clearInterval(timer);
        document.removeEventListener('visibilitychange', on_visibility);
        bench_sound.set_loops([]);
    });
    return { live_note: parts.feedback, directory, refresh_boards };
}

/** The definition id of a machine item, or null for anything else (or a machine without one yet). */
function machine_id_of(item: Item): string | null {
    return typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.machine_id : null;
}
