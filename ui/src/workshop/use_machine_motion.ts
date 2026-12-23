// External
import { Vector3 } from 'three';
import { onBeforeUnmount, shallowRef, watch } from 'vue';

// Ours
import type { BoardView, Item } from '@shared-types/generated';
import { bench_sound, is_muted, is_workshop_sound_on } from '../sound';
import { RoomEffects } from './room_effects';
import { on_volume_change } from '../sound/preferences';
import type { RoomEmitter } from '../sound/room_mix';
import { provide_room_telemetry } from './room_telemetry';
import { provide_machine_readings } from './machine_readings';
import { monitor_row, provide_machine_monitor } from './machine_monitor';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { use_workshop_store } from '../stores/workshop';
import type { MachineAccess } from './machine_contents';
import { note_active_tool } from './spindle_contents';
import { use_room_workpiece } from './use_room_workpiece';
import { powered_target } from './links';
import { MotionSchedule } from './motion_schedule';
import type { MotionOutcome } from './motion_schedule';
import { MachineDefinitionLoader } from './machine_definitions';
import { DexieMachineDefinitionStore } from '../persistence/machine_definition_store';
import { take_server_definition, take_stored_definitions } from './early_reads';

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
        read_server: machine_id => take_server_definition(machine_id) ?? services.api.get_machine(machine_id, signal), store: new DexieMachineDefinitionStore(), now: () => performance.now(), early_stored: take_stored_definitions,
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
        room.models.mesh_source ??= {
            api: services.api,
            changed: failures => {
                if (signal.aborted || scene() !== room) return;
                if (failures.length) store.announcement = { text: failures.join(', ') };
                room.wake();
            },
        };
        for (const item of machine_items()) {
            const machine_id = machine_id_of(item);
            const known = machine_id === null ? undefined : loader.peek(machine_id);
            if (known === undefined || (defined.get(item.item_id) === known.text && room.models.has(item.item_id))) continue;
            parts.drop(item.item_id);
            room.define_machine(item.item_id, known.definition);
            defined.set(item.item_id, known.text);
        }
    }
    // The browser's stored copies are read at once, before any machine id is known.
    void loader.preload_stored();
    // Requested as soon as the workshop is known, before the room exists; applied the moment each one arrives. This
    // watcher is registered before the page's, so definitions already known are in place before the room is first built.
    const stop_prefetch = watch(() => store.workshop, () => {
        loader.request_all(machine_items().map(item => machine_id_of(item)!));
        const room = scene();
        if (room !== null && !signal.aborted) apply_definitions(room);
    }, { immediate: true });
    const stop_listening = loader.subscribe(() => {
        const room = scene();
        if (room !== null && !signal.aborted && !document.hidden) apply_definitions(room);
    });
    let active = '';
    let refresh_at = 0;
    const telemetry = provide_room_telemetry();
    const readings = provide_machine_readings();
    let audio_room: WorkshopScene | null = null;
    let audio_sessions: ReadonlyMap<string, string> = new Map();
    const world_position = new Vector3();
    const world_right = new Vector3();
    const effects = new RoomEffects({
        now: () => performance.now(),
        publish: loops => bench_sound.set_loops(loops),
        play: cue => { if (!document.hidden) bench_sound.play(cue); },
        read: () => {
            const room = audio_room;
            if (!room || scene() !== room || signal.aborted || document.hidden || !bench_sound.enabled) return null;
            const { readings, expires_at } = telemetry.live(audio_sessions, performance.now());
            const camera = room.eye.camera;
            camera.updateWorldMatrix(true, false);
            const position = world_position.setFromMatrixPosition(camera.matrixWorld).toArray();
            const right = world_right.setFromMatrixColumn(camera.matrixWorld, 0).normalize().toArray();
            const emitters: RoomEmitter[] = [];
            for (const [id, loops] of readings) {
                if (loops.length === 0) continue;
                const origin = room.emitter_origin(id, world_position);
                if (origin) emitters.push({ id, loops, centre: origin.toArray() });
            }
            return { expires_at, emitters, listener: { position, right } };
        },
    });
    let last_position: number[] = [];
    let last_right: number[] = [];
    function camera_moved(): void {
        if (!audio_room || document.hidden || !bench_sound.enabled) return;
        const camera = audio_room.eye.camera;
        camera.updateWorldMatrix(true, false);
        const position = world_position.setFromMatrixPosition(camera.matrixWorld);
        const right = world_right.setFromMatrixColumn(camera.matrixWorld, 0).normalize();
        if (last_position.length && Math.hypot(position.x - last_position[0]!, position.y - last_position[1]!, position.z - last_position[2]!) < 0.01
            && right.x * last_right[0]! + right.y * last_right[1]! + right.z * last_right[2]! > 0.999847695) return;
        last_position = position.toArray();
        last_right = right.toArray();
        effects.update();
    }
    watch([is_muted, is_workshop_sound_on], () => effects.update(true));
    const stop_volume = on_volume_change(() => effects.refresh_volume());
    const monitor = provide_machine_monitor();

    const previous = new Map<string, { phase: string; identity: string }>();
    /** Evaluates the shared reading of one machine and shows it on its tower. */
    function publish(room: WorkshopScene, item: Item): void {
        const target = powered_target(item);
        const session = session_of(item);
        const binding = target && session ? { item_id: item.item_id, board_id: target.board_id, session_id: session } : null;
        if (!binding) readings.drop(item.item_id);
        const caution = item.state.warning ?? null;
        const reading = readings.evaluate(item.item_id, binding, {
            is_powered: item.state.powered, is_power_requested: item.state.powered, caution: caution === '' ? null : caution,
        });
        const { snapshot, report } = readings.live(item.item_id, binding);
        if (room.view?.item_id === item.item_id) room.instrument.update(reading.is_snapshot_fresh ? snapshot?.value.machine ?? null : null, report, binding?.board_id ?? '');
        monitor.publish(monitor_row({
            item, workshop: store.workshop, reading, report, board_id: target?.board_id ?? null,
            board: target ? directory.value.get(target.board_id) ?? null : null,
            snapshot: snapshot === null ? null : { value: snapshot.value, at_ms: Date.now() - snapshot.age_ms },
        }));
        const id = item.item_id;
        const old = previous.get(id);
        if (old && old.identity !== reading.identity) room.dials.forget(id);
        if (old?.phase !== 'fault' && reading.phase === 'fault') {
            room.dials.invalidate_for_stop(id);
            store.announcement = { text: item.name + ' · Fault · ' + reading.detail };
        }
        previous.set(id, { phase: reading.phase, identity: reading.identity });
        const machine_id = machine_id_of(item);
        const spindles = machine_id ? loader.peek(machine_id)?.definition.peripherals.filter(p => p.type === 'spindle') : null;
        const spindle = spindles?.length === 1 ? spindles[0] : null;
        if (spindle) {
            const speed = reading.peripherals.get(spindle.peripheral_id);
            room.spindle_speed(id, speed?.value ?? null, speed?.spindle?.target_rpm ?? null, spindle.max_rpm);
        }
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
        const board_id = item.kind.machine.board_ids[0] ?? '';
        const process = directory.value.get(board_id)?.status.pid;
        const state = await services.api.get_state(session, signal);
        if (!valid() || session !== session_of(store.workshop?.items[id]) || process !== directory.value.get(board_id)?.status.pid) return 'aborted';
        if (!state.is_ok) {
            telemetry.drop(id);
            room.chips.forget_reading(id);
            effects.update(true);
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
                telemetry.drop(id);
                effects.update(true);
                void loader.request(machine_id);
                return 'ok';
            }
        }
        const observation = { machine: id, session, snapshot: state.value };
        room.navigation?.tracking.accept(room.models, id, session, state.value);
        const cues = telemetry.record(id, observation, known?.definition.tree.joints.map(joint => joint.kind));
        for (const cue of cues) effects.notify(JSON.stringify([id, session, state.value.generation, state.value.sim_time_us, cue]), cue);
        effects.update(state.value.session.is_paused || state.value.session.state !== 'running');
        readings.observe_snapshot(id, session, state.value);
        parts.update(observation);
        const current = store.workshop?.items[id];
        if (current) publish(room, current);
        const machine = state.value.machine;
        if (note_active_tool(id, machine?.tool.active_tool ?? null, machine?.tool.loaded_slot ?? null, machine?.tool.assemblies)) room.wake();
        if (!machine) { if (room.models.set_peripherals(id, [], false)) room.wake(); return 'ok'; }
        room.models.set_paused(id, state.value.session.is_paused);
        const changed = room.models.set_joints(id, machine.joint_values);
        if (machine.parts?.placed && room.models.show_placements(id, machine.parts)) room.wake();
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
            scene()?.chips.quiet();
            effects.clear();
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
            } else { note_active_tool(id, null); if (room.models.set_peripherals(id, [], false)) room.wake(); publish(room, item); }
            if (session) pending.push(item);
        }
        loader.request_all(items.flatMap(item => machine_id_of(item) ?? []));
        apply_definitions(room);
        room.navigation?.tracking.reconcile(sessions);
        parts.reconcile(sessions);
        const present = new Set(items.map(item => item.item_id));
        monitor.keep(present);
        for (const id of previous.keys()) if (!present.has(id)) {
            previous.delete(id); readings.drop(id); room.set_phase(id, null); room.dials.forget(id);
        }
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
        if (audio_room !== room) {
            if (audio_room) audio_room.on_listener_moved = undefined;
            effects.clear();
            telemetry.clear();
            audio_room = room;
            last_position = [];
            room.on_listener_moved = camera_moved;
        }
        const bindings_changed = sessions.size !== audio_sessions.size || [...sessions].some(([id, session]) => audio_sessions.get(id) !== session);
        audio_sessions = sessions;
        if (bindings_changed) effects.update(true);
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
        stop_volume();
        stop_listening();
        for (const job of reading.values()) job.request.abort();
        reading.clear();
        window.clearInterval(timer);
        document.removeEventListener('visibilitychange', on_visibility);
        if (audio_room) audio_room.on_listener_moved = undefined;
        effects.clear();
        telemetry.clear();
    });
    return { live_note: parts.feedback, directory, refresh_boards };
}

/** The definition id of a machine item, or null for anything else (or a machine without one yet). */
function machine_id_of(item: Item): string | null {
    return typeof item.kind !== 'string' && 'machine' in item.kind ? item.kind.machine.machine_id : null;
}
