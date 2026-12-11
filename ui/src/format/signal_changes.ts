// External
import type { Snapshot } from '@shared-types/generated';

/** What switched between two snapshots: endstops, probes and outputs, each with its simulated time. */
export function signal_changes(previous: Snapshot, next: Snapshot): string[] {
    const before = previous.machine;
    const after = next.machine;
    if (!before || !after) return [];
    const at = `${(next.sim_time_us / 1_000_000).toFixed(3)} s`;
    const changes: string[] = [];
    for (const [name, list, old] of [['endstop', after.endstops, before.endstops], ['probe', after.probes, before.probes]] as const) {
        for (const sensor of list) {
            const was = old.find(item => item.id === sensor.id);
            if (was && was.triggered !== sensor.triggered) changes.push(`${at}: ${name} ${sensor.id} ${sensor.triggered ? 'triggered' : 'released'}`);
        }
    }
    for (const device of after.peripherals) {
        const was = before.peripherals.find(item => item.peripheral_id === device.peripheral_id);
        if (was && was.is_on !== device.is_on) changes.push(`${at}: ${device.peripheral_id} turned ${device.is_on ? 'on' : 'off'}`);
    }
    return changes;
}
