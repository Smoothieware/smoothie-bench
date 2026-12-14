// External
import { onBeforeUnmount } from 'vue';

// Ours
import { bench_sound } from '../sound';
import type { LoopSpec } from '../sound/player';
import { machine_loops } from '../sound/machine_sounds';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import type { use_workshop_store } from '../stores/workshop';
import { session_of_machine, type MachineAccess } from './machine_contents';

const PERIOD_MS = 250;

/** The machines of the room are drawn from their definitions and move as their simulators say they do. */
export function use_machine_motion(store: ReturnType<typeof use_workshop_store>, scene: () => WorkshopScene | null, services: MachineAccess['services']): void {
    const sessions = new Map<string, string>();
    let is_reading = false;

    async function read(): Promise<void> {
        if (is_reading || document.hidden) return;
        is_reading = true;
        const loops: LoopSpec[] = [];
        try {
            for (const item of store.items) {
                if (typeof item.kind === 'string' || !('machine' in item.kind)) continue;
                const machine_id = item.kind.machine.machine_id;
                const room = scene();
                if (machine_id !== null && room !== null && !room.models.has(item.item_id)) {
                    const definition = await services.api.get_machine(machine_id);
                    if (definition.is_ok) room.define_machine(item.item_id, definition.value);
                }
                if (!item.state.powered) { sessions.delete(item.item_id); if (scene()?.models.set_peripherals(item.item_id, [], false) === true) scene()?.wake(); continue; }
                const session_id = sessions.get(item.item_id) ?? await session_of_machine(services, item);
                if (session_id === null) continue;
                sessions.set(item.item_id, session_id);
                const state = await services.api.get_state(session_id);
                // A session that no longer answers is looked up again next time; the machine stays where it was.
                if (!state.is_ok) { sessions.delete(item.item_id); continue; }
                const values = state.value.machine?.joint_values;
                const room_now = scene();
                if (values === undefined || room_now === null) continue;
                const is_changed = room_now.models.set_joints(item.item_id, values);
                const machine = state.value.machine;
                // What runs is heard in the room; each machine keeps its own voices.
                if (machine !== null) loops.push(...machine_loops(null, { machine, sim_time_us: 0 }).map(one => ({ ...one, id: `${item.item_id}:${one.id}` })));
                if (room_now.models.set_peripherals(item.item_id, state.value.machine?.peripherals ?? [], true) || is_changed) room_now.wake();
            }
        } finally { bench_sound.set_loops(loops); is_reading = false; }
    }

    const timer = window.setInterval(() => void read(), PERIOD_MS);
    onBeforeUnmount(() => { window.clearInterval(timer); bench_sound.set_loops([]); });
}
