// External
import * as THREE from 'three';

// Ours
import type { Hold, Item } from '@shared-types/generated';
import type { RoomHit } from './room_pick';
import { paint } from './textures';
import { point_of } from './work_area';

/** A tool of the rail: each way of holding a blank, and the wrench for the collet nut. */
export type HoldTool = Exclude<Hold, 'resting' | 'chucked'> | 'wrench';
/** Instruments lie on the rail only when they can be used: owned, and on a machine that is running. */
export type Instrument = 'height' | 'calipers' | 'thermometer' | 'spatula';
export type RailTool = HoldTool | Instrument;

export const TOOL_WORDS: Readonly<Record<RailTool, string>> = {
    taped: 'Tape', glued: 'Glue', screwed: 'Screwdriver', vised: 'Vise handle', clamped: 'Clamps', vacuum: 'Vacuum switch', magnetic: 'Magnet', wrench: 'Wrench',
    height: 'Height gauge', calipers: 'Calipers', thermometer: 'IR thermometer', spatula: 'Spatula',
};
const INSTRUMENTS: readonly Instrument[] = ['height', 'calipers', 'thermometer', 'spatula'];

export function is_instrument(tool: RailTool): tool is Instrument { return (INSTRUMENTS as readonly string[]).includes(tool); }

/** Which instruments a machine in view can be used with. */
export function instruments_for(machine: Item, items: readonly Item[], is_printer: boolean): Instrument[] {
    if (!machine.state.powered) return [];
    const owns = (part: string) => items.some(item => item.location !== 'trash' && item.catalogue_id.includes(part));
    return INSTRUMENTS.filter(tool => tool === 'height' || (tool === 'calipers' && owns('caliper'))
        || (tool === 'thermometer' && is_printer && owns('thermometer')) || (tool === 'spatula' && is_printer));
}
const HOLD_TOOLS = (Object.keys(TOOL_WORDS) as RailTool[]).filter(tool => !(['height', 'calipers', 'thermometer', 'spatula'] as string[]).includes(tool));
const SPACING_M = 0.07;
const PREFIX = 'rail:';

/** What using a tool on a thing asks for, or why it does nothing. Using a hold again takes it off. */
export type ToolUse = { hold: { item_id: string; hold: Hold } } | { tight: { item_id: string; tight: boolean } } | { refusal: string };

/** Tools of the rail that are bought in the shop and not owned: they lie there as ghosts. */
export function absent_tools(items: readonly Item[]): RailTool[] {
    return items.some(item => item.location !== 'trash' && item.catalogue_id === 'tape') ? [] : ['taped'];
}

export function use_tool(tool: HoldTool, target: Item | undefined, items: readonly Item[], machine_id: string): ToolUse {
    if (tool === 'wrench') {
        // On loose stock in clamps or a vise the wrench turns the knob or screw; once that is tight it goes on to the collet nut.
        if (target?.kind === 'stock' && (target.state.hold === 'clamped' || target.state.hold === 'vised') && !target.state.tight) {
            return { tight: { item_id: target.item_id, tight: true } };
        }
        const held = items.find(item => typeof item.location !== 'string' && 'on_machine' in item.location
            && item.location.on_machine.machine === machine_id && item.location.on_machine.mount === 'tool_mount');
        return held === undefined ? { refusal: 'There is no tool in the collet.' } : { tight: { item_id: held.item_id, tight: !held.state.tight } };
    }
    if (target === undefined || target.kind !== 'stock') return { refusal: `${TOOL_WORDS[tool]}: use it on a block on the bed.` };
    if (target.state.hold !== tool && absent_tools(items).includes(tool)) return { refusal: `You own no ${TOOL_WORDS[tool].toLowerCase()}: order it from the shop on the computer.` };
    return { hold: { item_id: target.item_id, hold: target.state.hold === tool ? 'resting' : tool } };
}

function mesh(geometry: THREE.BufferGeometry, color: number, x = 0, y = 0, z = 0): THREE.Mesh {
    const made = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial({ color, roughness: 0.5, metalness: 0.2 }));
    made.position.set(x, y, z);
    made.castShadow = true;
    return made;
}

/** The shape of one tool, lying on the rail. */
function tool_shape(tool: RailTool): THREE.Mesh[] {
    const box = (w: number, h: number, d: number) => new THREE.BoxGeometry(w, h, d);
    const rod = (r: number, h: number) => new THREE.CylinderGeometry(r, r, h, 14);
    switch (tool) {
        case 'taped': return [mesh(new THREE.TorusGeometry(0.02, 0.009, 10, 24), 0xd9c27a, 0, 0.01).rotateX(Math.PI / 2)];
        case 'glued': return [mesh(rod(0.012, 0.05), 0xe9e4d8, 0, 0.012).rotateX(Math.PI / 2), mesh(rod(0.007, 0.018), 0xe8a020, 0, 0.012, 0.033).rotateX(Math.PI / 2)];
        case 'screwed': return [mesh(rod(0.012, 0.035), 0xc2392f, 0, 0.012, -0.016).rotateX(Math.PI / 2), mesh(rod(0.004, 0.04), 0xb8bec6, 0, 0.012, 0.022).rotateX(Math.PI / 2)];
        case 'vised': return [mesh(rod(0.005, 0.06), 0xb8bec6, 0, 0.01).rotateZ(Math.PI / 2), mesh(new THREE.SphereGeometry(0.009), 0x22252c, 0.032, 0.01), mesh(box(0.014, 0.018, 0.018), 0x22252c, -0.028, 0.01)];
        case 'clamped': return [mesh(box(0.016, 0.014, 0.055), 0x2f7fd1, -0.012, 0.01), mesh(box(0.016, 0.014, 0.055), 0x2f7fd1, 0.012, 0.01), mesh(rod(0.005, 0.03), 0xb8bec6, -0.012, 0.022), mesh(rod(0.005, 0.03), 0xb8bec6, 0.012, 0.022)];
        case 'vacuum': return [mesh(box(0.045, 0.016, 0.04), 0x3a3f4b, 0, 0.008), mesh(rod(0.012, 0.012), 0x35d06a, 0, 0.022)];
        case 'magnetic': return [mesh(box(0.014, 0.014, 0.045), 0xc2392f, -0.014, 0.01), mesh(box(0.014, 0.014, 0.045), 0xc2392f, 0.014, 0.01), mesh(box(0.042, 0.014, 0.014), 0xb8bec6, 0, 0.01, -0.028)];
        case 'height': return [mesh(box(0.03, 0.012, 0.03), 0x3a3f4b, 0, 0.007), mesh(rod(0.004, 0.045), 0xe0b64a, 0, 0.036)];
        case 'calipers': return [mesh(box(0.014, 0.008, 0.07), 0xb8bec6, -0.008, 0.006), mesh(box(0.03, 0.008, 0.01), 0xb8bec6, 0, 0.006, -0.03), mesh(box(0.028, 0.012, 0.022), 0x22252c, -0.008, 0.012, 0.004)];
        case 'thermometer': return [mesh(box(0.026, 0.024, 0.05), 0xf0b429, 0, 0.014), mesh(box(0.018, 0.018, 0.03), 0x22252c, 0, 0.012, 0.036)];
        case 'spatula': return [mesh(box(0.038, 0.003, 0.034), 0xb8bec6, 0, 0.005, -0.02), mesh(rod(0.007, 0.045), 0xc2392f, 0, 0.008, 0.022).rotateX(Math.PI / 2)];
        case 'wrench': return [mesh(box(0.012, 0.008, 0.07), 0xaab2bd, 0, 0.006), mesh(new THREE.TorusGeometry(0.014, 0.006, 8, 20, Math.PI * 1.5), 0xaab2bd, 0, 0.006, 0.045).rotateX(Math.PI / 2)];
    }
}

/** The board of tools beside the machine in view: a click picks one up or puts it back. */
export class ToolRail {
    public held: RailTool | null = null;
    private readonly cursors = new Map<RailTool, string>();
    public constructor(private readonly on_change: (held: RailTool | null) => void = () => {}) {}

    private tools: readonly RailTool[] = HOLD_TOOLS;
    private group: THREE.Group | null = null;

    /** Lays the rail left of the machine, at the height of its feet; with no machine in view the tool is put back. */
    public lay(room: THREE.Group, host: THREE.Object3D | undefined, size_mm: readonly [number, number, number] | undefined, extra: readonly Instrument[] = [], absent: readonly RailTool[] = []): void {
        if (host === undefined || size_mm === undefined) { if (this.held) this.take(null); this.group = null; return; }
        const group = new THREE.Group();
        group.name = 'tool-rail';
        this.tools = [...HOLD_TOOLS, ...extra];
        if (this.held && !this.tools.includes(this.held)) this.take(null);
        const length = this.tools.length * SPACING_M;
        const plank = mesh(new THREE.BoxGeometry(0.11, 0.014, length + 0.03), 0x6b4a2c);
        group.add(plank);
        this.tools.forEach((tool, index) => {
            const one = new THREE.Group();
            one.name = PREFIX + tool;
            one.add(...tool_shape(tool));
            if (absent.includes(tool)) one.traverse(part => { if (part instanceof THREE.Mesh) Object.assign(part.material as THREE.MeshStandardMaterial, { transparent: true, opacity: 0.28 }); });
            // A generous, invisible pad so a small tool is easy to take.
            const pad = mesh(new THREE.BoxGeometry(0.1, 0.03, SPACING_M - 0.008), 0, 0, 0.012);
            (pad.material as THREE.MeshStandardMaterial).visible = false;
            one.add(pad);
            one.position.set(0, 0.008, -length / 2 + SPACING_M * (index + 0.5));
            group.add(one);
        });
        const at = point_of({ x_mm: -size_mm[0] / 2 - 90, y_mm: -20 }, host.position, host.rotation.y);
        group.rotation.y = host.rotation.y;
        group.position.set(at.x, host.position.y - size_mm[2] / 2000 + 0.008, at.z);
        room.add(group);
        this.group = group;
        this.show();
    }

    /** Takes a tool, or uses the held one on the thing under the pointer; true when the click was the rail's. */
    public click(raycaster: THREE.Raycaster, thing: () => RoomHit | null, use: (tool: RailTool, hit: RoomHit) => void): boolean {
        const tool = this.pick(raycaster);
        if (tool !== null) { this.take(tool); return true; }
        const hit = this.held === null ? null : thing();
        if (hit !== null) use(this.held!, hit);
        return hit !== null;
    }

    /** What the pointer over the room shows while the rail matters; null when it does not. */
    public over(raycaster: THREE.Raycaster): { words: string | null; cursor: string } | null {
        const tool = this.pick(raycaster);
        return tool === null && this.held === null ? null : { words: tool === null ? null : TOOL_WORDS[tool], cursor: this.cursor() };
    }

    /** The next tool along the rail, then back to an empty hand: the keyboard's way of taking one. */
    public cycle(step: 1 | -1): RailTool | null {
        const slots: readonly (RailTool | null)[] = [null, ...this.tools];
        this.held = slots[(slots.indexOf(this.held) + step + slots.length) % slots.length] ?? null;
        this.on_change(this.held);
        this.show();
        return this.held;
    }

    private pick(raycaster: THREE.Raycaster): RailTool | null {
        let node: THREE.Object3D | null = this.group === null ? null : raycaster.intersectObject(this.group, true)[0]?.object ?? null;
        while (node !== null && !node.name.startsWith(PREFIX)) node = node.parent;
        return node === null ? null : node.name.slice(PREFIX.length) as RailTool;
    }

    public take(tool: RailTool | null): void {
        this.held = tool === this.held ? null : tool;
        this.on_change(this.held);
        this.show();
    }

    /** The cursor that draws the held tool by name; empty when the hand is. */
    public cursor(): string {
        if (this.held === null) return '';
        const cached = this.cursors.get(this.held);
        if (cached) return cached;
        const words = TOOL_WORDS[this.held];
        const canvas = paint(128, 32, context => {
            context.fillStyle = '#fff4d6';
            context.fillRect(18, 6, 110, 22);
            context.fillStyle = '#3a2413';
            context.fillRect(0, 0, 8, 8);
            context.font = 'bold 14px sans-serif';
            context.fillText(words, 24, 22);
        });
        const url = (canvas.image as Partial<HTMLCanvasElement> | undefined)?.toDataURL?.();
        canvas.dispose();
        const cursor = url === undefined ? 'crosshair' : `url(${url}) 2 2, crosshair`;
        this.cursors.set(this.held, cursor);
        return cursor;
    }

    private show(): void {
        for (const tool of this.tools) {
            const one = this.group?.getObjectByName(PREFIX + tool);
            if (one !== undefined) one.position.y = this.held === tool ? 0.045 : 0.008;
        }
    }
}

/** What holds a blank, drawn on it: tape over its edges, screws in its corners, a bead of glue, a magnet. */
export function build_hold_marks(hold: Hold, size_mm: readonly [number, number, number]): THREE.Group {
    const [w, d, h] = [size_mm[0] / 1000, size_mm[1] / 1000, size_mm[2] / 1000];
    const group = new THREE.Group();
    group.name = `hold:${hold}`;
    const corners = [[-1, -1], [1, -1], [-1, 1], [1, 1]] as const;
    if (hold === 'taped') for (const side of [-1, 1]) group.add(mesh(new THREE.BoxGeometry(w * 0.18, 0.002, d + 0.03), 0xd9c27a, side * w * 0.36, h / 2 + 0.001));
    if (hold === 'screwed') for (const [x, z] of corners) group.add(mesh(new THREE.CylinderGeometry(0.006, 0.006, 0.006, 10), 0x3a3f4b, x * (w / 2 - 0.01), h / 2 + 0.003, z * (d / 2 - 0.01)));
    if (hold === 'glued') group.add(mesh(new THREE.BoxGeometry(w * 0.98, 0.0004, d * 0.98), 0xb88240, 0, -h / 2 + 0.0002));
    if (hold === 'vacuum') group.add(mesh(new THREE.BoxGeometry(w + 0.02, 0.008, d + 0.02), 0x22252c, 0, -h / 2 + 0.004));
    if (hold === 'magnetic') group.add(mesh(new THREE.BoxGeometry(w * 0.5, 0.012, 0.016), 0xc2392f, 0, -h / 2 + 0.006, d / 2 + 0.01));
    if (hold === 'clamped') for (const side of [-1, 1]) group.add(mesh(new THREE.BoxGeometry(0.05, 0.012, 0.018), 0x2f7fd1, side * (w / 2 + 0.01), h / 2 + 0.006));
    return group;
}
