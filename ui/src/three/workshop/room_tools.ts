// External
import type { Camera, Raycaster, Vector3 } from 'three';

// Ours
import type { RoomHit } from './room_pick';
import type { RoomParts } from './room_parts';
import type { WorkshopSceneEvents } from './scene_events';
import { ToolRail, is_inspect_instrument } from './tool_rail';
import type { RailTool } from './tool_rail';
import type { RoomChips } from './room_chips';
import { InspectionHands } from './inspection_hands';

interface ToolHost {
    canvas: HTMLCanvasElement;
    chips: RoomChips;
    subject(): string | null;
    events: WorkshopSceneEvents;
    parts: RoomParts;
    ray: Raycaster;
    pick: () => RoomHit | null;
    wake: () => void;
    camera_action: (name: 'home' | 'follow' | 'focus' | 'auto') => void;
    camera: () => Camera;
    focus_collision: (world: () => Vector3) => void;
}

/** A tool on the rail, an instrument on the machine and a contact on live stock are distinct targets. */
export class RoomTools extends ToolRail {
    private readonly hands: InspectionHands;
    private previous: RailTool | null = null;

    public constructor(private readonly host: ToolHost) {
        super(held => {
            this.hands.put_away(is_inspect_instrument(this.previous) ? this.previous : null);
            if (held !== 'brush') host.chips.release();
            this.previous = held;
            host.parts.gauge(held === 'height');
            host.parts.clear_measurement();
            host.events.on_hint?.(null);
            host.canvas.style.cursor = '';
            host.wake();
        });
        this.hands = new InspectionHands(host);
    }

    /** The section drag owns the pointer after a press on the stock. */
    public drag(event: PointerEvent): boolean { return (this.held === 'brush' && this.host.chips.drag(this.host.ray.ray)) || this.hands.move(event); }

    /** Ends a section drag or a held comparison. */
    public release(): boolean { const used = this.host.chips.release() || this.hands.release(); if (used) this.host.wake(); return used; }

    /** A wheel over the stock steps a held section gauge. */
    public wheel(event: WheelEvent): boolean { return this.hands.wheel(event, is_inspect_instrument(this.held) ? this.held : null); }

    /** Inspection keys in the close-up (B, and arrows, Enter, Space, Escape with the gauge). */
    public key(event: KeyboardEvent): boolean {
        const subject = this.host.subject();
        if (this.held === 'brush' && subject && !event.repeat && event.key === 'Enter') {
            this.host.chips.clear(subject);
            return true;
        }
        const used = this.hands.key(event, is_inspect_instrument(this.held) ? this.held : null);
        if (used) this.host.wake();
        return used;
    }

    public dispose(): void { this.hands.dispose(); this.dispose_gauge_display(); }

    /** The accessible rail and the keyboard share one dispatch path. */
    public camera_action(name: 'home' | 'follow' | 'focus' | 'auto'): void {
        if (this.held === null || name === 'home' || name === 'auto') this.host.camera_action(name);
    }

    /** Keep the existing whole-stock measurement for the machine and unmeshed blanks. */
    public press(event: PointerEvent, machine: string): boolean {
        const { ray, pick, events, canvas, wake } = this.host;
        if (this.held === 'brush' && this.host.chips.press(machine, ray.ray)) return true;
        const control = this.gauge_control(ray);
        if (control && this.hands.gauge_action(control)) { wake(); return true; }
        const used = this.click(ray, pick, (tool, first) => {
            const hit = tool === 'calipers' || is_inspect_instrument(tool) ? this.touch(first) : first;
            if (tool === 'calipers' && (hit.surface || this.host.parts.live_tiles?.has_section)) this.hint(event, this.host.parts.measure(hit.surface ?? null, true, this.probe_scene(event)));
            else if (is_inspect_instrument(tool)) this.hint(event, this.hands.press(tool, event, hit));
            else if (tool !== 'brush') events.on_tool?.(tool, hit.id, machine);
        });
        if (used) { canvas.style.cursor = this.cursor(); wake(); }
        return used;
    }

    /** A jaw tracks the moving part while the pointer is over it. */
    public hover(event: PointerEvent): boolean {
        const over = this.over(this.host.ray);
        if (!over) return false;
        this.host.canvas.style.cursor = over.cursor || 'pointer';
        const control = this.gauge_control(this.host.ray);
        let words = control === null ? over.words : control === 'axis' ? 'Turn the section to the next axis' : 'Flip the cut side';
        if (words === null && this.held === 'brush') words = 'Drag over the bed to sweep chips. Enter clears the tray.';
        if (words === null && this.held === 'height') {
            const hit = this.host.pick();
            const sample = hit?.surface ? this.host.parts.inspect(hit.surface) : null;
            words = sample ? `${sample} · green is finest, red is coarsest` : 'Click the machine to check tool height';
        }
        if (words === null && is_inspect_instrument(this.held)) words = this.hands.hover(this.held);
        if (words === null && this.held === 'calipers') {
            const first = this.host.pick();
            const hit = first && this.touch(first);
            if (hit?.surface || this.host.parts.live_tiles?.has_section) {
                words = this.host.parts.measure(hit?.surface ?? null, false, this.probe_scene(event));
                this.host.wake();
            } else if (hit) words = 'Click for overall stock dimensions';
        }
        this.hint(event, words);
        return true;
    }

    /**
     * An instrument touches the live stock even where a fixture face lies flush in front of it (a vise base under a
     * vised block): the drawn stock within 20 mm behind the first thing hit counts as touched.
     */
    private touch(hit: RoomHit): RoomHit {
        if (hit.surface) return hit;
        const live = this.host.parts.live_tiles?.surface_along(this.host.ray);
        const first = hit.point ? this.host.ray.ray.origin.distanceTo(hit.point) : Infinity;
        return live && live.distance <= first + 0.02 ? { ...hit, surface: live.point, surface_normal: live.normal } : hit;
    }

    /** The pointer as the caliper probe sees it; Alt places a jaw without snapping. */
    private probe_scene(event: PointerEvent) {
        return { camera: this.host.camera(), canvas: this.host.canvas, client_x: event.clientX, client_y: event.clientY, is_free: event.altKey };
    }

    /** Reuse the room's edge-aware hint beside the cursor. */
    private hint(event: PointerEvent, text: string | null): void {
        const rect = this.host.canvas.getBoundingClientRect();
        this.host.events.on_hint?.(text === null ? null : { text, x: event.clientX - rect.left, y: event.clientY - rect.top });
    }
}
