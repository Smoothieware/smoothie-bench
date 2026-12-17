// External
import type { Object3D } from 'three';

// Ours
import type { ProbeResult, Snapshot } from '@shared-types/generated';
import type { WebSocketService } from '../services/WebSocketService';
import { ProbeMarks } from '../three/ProbeMarks';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { STAGE_LAYER } from '../three/workshop/stage_focus';

interface Watching {
    key: string;
    machine: string;
    session: string;
    frame: Object3D;
    dispose: () => void;
}

/** Show new measured contacts briefly. History and firmware delivery evidence belong to the simulation page. */
export function room_probes(ws: WebSocketService) {
    let watching: Watching | null = null;

    /** A different machine, part or generation must not inherit marks or callbacks. */
    function clear(): void {
        const old = watching;
        watching = null;
        old?.dispose();
    }

    /** Subscribe during close inspection, including tool setting on an empty bed. */
    function look(room: WorkshopScene, observation: { machine: string; session: string; snapshot: Snapshot }): void {
        const { session, machine, snapshot } = observation;
        const frame = room.models.part_frame(machine);
        if (!frame) return clear();
        const key = JSON.stringify([machine, session, snapshot.generation, snapshot.workpiece?.id, snapshot.workpiece?.epoch]);
        if (watching?.key === key && watching.frame === frame) return;
        clear();
        const marks = new ProbeMarks();
        frame.add(marks.group);
        let next = snapshot.probe_result_cursor;
        let timer: ReturnType<typeof setTimeout> | null = null;
        let contacts: ProbeResult[] = [];
        ws.connect();
        const stop = ws.subscribe({ kind: 'probe_results', session_id: session }, {
            on_probe_result: ({ result }) => {
                if (!watching || watching.frame !== frame || watching.key !== key || room.view?.item_id !== machine) return;
                // The same index may arrive again when the firmware acknowledges a transition.
                if (result.index < next || !result.is_contact || result.source === 'endstop') return;
                next = result.index + 1;
                contacts = [...contacts.slice(-7), result];
                marks.sync(contacts);
                marks.group.traverse(node => {
                    node.layers.enable(STAGE_LAYER);
                    node.raycast = () => {};
                    node.userData.probe_mark = true;
                });
                room.wake();
                if (timer !== null) clearTimeout(timer);
                timer = setTimeout(() => {
                    contacts = [];
                    marks.sync([]);
                    room.wake();
                }, 5000);
            },
        });
        watching = { key, machine, session, frame, dispose: () => {
            stop();
            if (timer !== null) clearTimeout(timer);
            marks.dispose();
            room.wake();
        } };
    }

    /** Stop a departed view before the next snapshot arrives. */
    function retain(machine: string | null, powered: ReadonlyMap<string, string>): void {
        if (watching && (watching.machine !== machine || powered.get(watching.machine) !== watching.session)) clear();
    }

    return { look, clear, retain };
}
