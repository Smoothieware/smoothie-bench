// External
import * as THREE from 'three';

// Ours
import type { Snapshot } from '@shared-types/generated';
import type { MachineModels } from './machine_models';

interface Sample {
    session: string;
    identity: string;
    time: number;
    paused: boolean;
    position: () => THREE.Vector3;
}

/** Interpret accepted observations once, then read the same joint interpolation as the visible tool. */
export class ToolTracking {
    /** Use the navigation clock for both frame easing and snapshot expiry. */
    public constructor(private readonly now: () => number) {}

    private readonly samples = new Map<string, Sample>();
    private readonly problems = new Map<string, string>();

    /** Do not retain a detached model or let a different session inherit the old tip. */
    public drop(item: string, reason: string): void {
        this.samples.delete(item);
        this.problems.set(item, reason);
    }

    /** Silence expires independently of the scheduler's next request. */
    public reconcile(sessions: ReadonlyMap<string, string>): void {
        for (const [id, sample] of this.samples) {
            if (sample.session !== sessions.get(id)) this.drop(id, 'Board disconnected');
        }
        for (const id of this.problems.keys()) if (!sessions.has(id)) this.problems.delete(id);
    }

    /** No transport is started by the camera. */
    public accept(models: Pick<MachineModels, 'tip_binding'>, id: string, session: string, snapshot: Snapshot): void {
        const machine = snapshot.machine;
        if (!machine?.pose_valid || machine.tool.tip_part_mm.length !== 3 || !machine.tool.tip_part_mm.every(Number.isFinite)) return this.drop(id, 'Tool position unavailable');
        if (!machine.tool.active_tool) return this.drop(id, 'No active tool');
        if (!['running', 'held'].includes(snapshot.session.state)) return this.drop(id, 'Board unavailable');
        const position = models.tip_binding(id, machine);
        if (!position) return this.drop(id, 'No matching tool mount');
        const identity = JSON.stringify([session, snapshot.generation, snapshot.session.boards.map(board => board.generation), machine.epoch, machine.tool.active_tool, machine.tool.selected_tool_number]);
        this.samples.set(id, { session, identity, time: this.now(), paused: snapshot.session.is_paused, position });
        this.problems.delete(id);
    }

    /** A reason doubles as the disabled rail control's tooltip. */
    public read(id: string): Sample | string {
        const sample = this.samples.get(id);
        if (!sample) return this.problems.get(id) ?? 'Board disconnected';
        return this.now() - sample.time >= 2000 ? 'Tool position expired' : sample;
    }
}

/** Resolve part millimetres into the tool link at sample time. At draw time only the displayed link moves it. */
export function bind_tip(point: THREE.Vector3, part: THREE.Matrix4, link: THREE.Matrix4): THREE.Vector3 | null {
    if (!part.determinant() || !link.determinant()) return null;
    const local = point.clone().applyMatrix4(part).applyMatrix4(link.clone().invert());
    return local.toArray().every(Number.isFinite) ? local : null;
}
