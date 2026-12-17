// External
import type { Raycaster } from 'three';

// Ours
import type { RoomHit } from './room_pick';
import type { RoomParts } from './room_parts';
import type { WorkshopSceneEvents } from './scene_events';
import { ToolRail } from './tool_rail';

interface ToolHost {
    canvas: HTMLCanvasElement;
    events: WorkshopSceneEvents;
    parts: RoomParts;
    ray: Raycaster;
    pick: () => RoomHit | null;
    wake: () => void;
    camera_action: (name: 'home' | 'follow' | 'focus') => void;
}

/** A tool on the rail, an instrument on the machine and a contact on live stock are distinct targets. */
export class RoomTools extends ToolRail {
    public constructor(private readonly host: ToolHost) {
        super(held => {
            host.parts.gauge(held === 'height');
            host.parts.clear_measurement();
            host.events.on_hint?.(null);
            host.canvas.style.cursor = '';
            host.wake();
        });
    }

    /** The accessible rail and the keyboard share one dispatch path. */
    public camera_action(name: 'home' | 'follow' | 'focus'): void {
        if (this.held === null || name === 'home') this.host.camera_action(name);
    }

    /** Keep the existing whole-stock measurement for the machine and unmeshed blanks. */
    public press(event: PointerEvent, machine: string): boolean {
        const { ray, pick, events, canvas, wake } = this.host;
        const used = this.click(ray, pick, (tool, hit) => {
            if (tool === 'calipers' && hit.surface) this.hint(event, this.host.parts.measure(hit.surface, true));
            else events.on_tool?.(tool, hit.id, machine);
        });
        if (used) { canvas.style.cursor = this.cursor(); wake(); }
        return used;
    }

    /** A jaw tracks the moving part while the pointer is over it. */
    public hover(event: PointerEvent): boolean {
        const over = this.over(this.host.ray);
        if (!over) return false;
        this.host.canvas.style.cursor = over.cursor || 'pointer';
        let words = over.words;
        if (words === null && this.held === 'height') {
            const hit = this.host.pick();
            const sample = hit?.surface ? this.host.parts.inspect(hit.surface) : null;
            words = sample ? `${sample} · green is finest, red is coarsest` : 'Click the machine to check tool height';
        }
        if (words === null && this.held === 'calipers') {
            const hit = this.host.pick();
            if (hit?.surface) {
                words = this.host.parts.measure(hit.surface, false);
                this.host.wake();
            } else if (hit) words = 'Click for overall stock dimensions';
        }
        this.hint(event, words);
        return true;
    }

    /** Reuse the room's edge-aware hint beside the cursor. */
    private hint(event: PointerEvent, text: string | null): void {
        const rect = this.host.canvas.getBoundingClientRect();
        this.host.events.on_hint?.(text === null ? null : { text, x: event.clientX - rect.left, y: event.clientY - rect.top });
    }
}
