// External
import * as THREE from 'three';

// Ours
import type { MachinePhase } from '../../workshop/machine_reading';

type Lamp = 'red' | 'amber' | 'green';
const LENS_NAME: Record<Lamp, string> = { red: 'lens:e24b3b', amber: 'lens:f0b429', green: 'lens:3fbf5f' };

/** How one phase lights the tower: the lamp, its strength (0…1) and whether it pulses. Red never blinks. */
export interface LampPlan {
    lamp: Lamp | null;
    strength: number;
    pulses: boolean;
}

/** The plan's priority table, one entry per phase. Stale data shows dim amber, never a stale green. */
export function lamp_plan(phase: MachinePhase): LampPlan {
    switch (phase) {
        case 'off': return { lamp: null, strength: 0, pulses: false };
        case 'fault': return { lamp: 'red', strength: 1, pulses: false };
        case 'starting': return { lamp: 'amber', strength: 1, pulses: true };
        case 'no_data': return { lamp: 'amber', strength: 0.3, pulses: false };
        case 'paused': case 'waiting': case 'caution': return { lamp: 'amber', strength: 1, pulses: false };
        case 'running': case 'ready': return { lamp: 'green', strength: 1, pulses: false };
    }
}

/** Slow pulse of the starting lamp: 0.35…1 at 0.8 Hz, steady at full strength in reduced motion. */
export function pulse_level(time_s: number, is_reduced_motion: boolean): number {
    return is_reduced_motion ? 1 : 0.675 + 0.325 * Math.sin(time_s * Math.PI * 1.6);
}

const SYMBOL: Record<MachinePhase, string> = {
    off: '○', fault: '✕', starting: '…', no_data: '?', waiting: '⌛', paused: '⏸', caution: '!', running: '▶', ready: '✓',
};
/** The printed symbol that distinguishes phases when motion and colour are reduced. */
export function phase_symbol(phase: MachinePhase): string { return SYMBOL[phase]; }

/**
 * Updates the lens materials of one tower in place. Each tower owns its materials, so this changes emissive intensity
 * only and never allocates. Returns true while the lamp pulses and needs another frame.
 */
export function apply_phase(tower: THREE.Object3D, phase: MachinePhase, options: { time_s: number; is_reduced_motion: boolean }): boolean {
    draw_symbol(tower, phase);
    const plan = lamp_plan(phase);
    const level = plan.pulses ? pulse_level(options.time_s, options.is_reduced_motion) : 1;
    for (const lamp of Object.keys(LENS_NAME) as Lamp[]) {
        const lens = tower.getObjectByName(LENS_NAME[lamp]);
        if (!(lens instanceof THREE.Mesh)) continue;
        const material = lens.material as THREE.MeshStandardMaterial;
        const is_lit = plan.lamp === lamp;
        material.emissive.setHex(is_lit ? Number(`0x${LENS_NAME[lamp].slice(5)}`) : 0x000000);
        material.emissiveIntensity = is_lit ? 1.6 * plan.strength * level : 0;
        material.opacity = is_lit ? 1 : 0.55;
        material.transparent = !is_lit;
    }
    return plan.pulses && !options.is_reduced_motion;
}

/**
 * The phases of every machine's tower in the room. The scene tells it which phase an item has and calls `step` each
 * frame; a tower that was rebuilt (a new object) is redrawn, and only a pulsing tower asks for continuous frames.
 */
export class TowerLights {
    private readonly phases = new Map<string, MachinePhase>();
    private readonly drawn = new WeakMap<THREE.Object3D, MachinePhase>();

    public constructor(
        private readonly tower_of: (item_id: string) => THREE.Object3D | undefined,
        private readonly is_reduced_motion: () => boolean,
    ) {}

    /** Sets the phase of one machine; null forgets it. True only when the phase changed, so a caller wakes the renderer only then. */
    public set(item_id: string, phase: MachinePhase | null): boolean {
        if ((this.phases.get(item_id) ?? null) === phase) return false;
        if (phase === null) this.phases.delete(item_id);
        else this.phases.set(item_id, phase);
        return true;
    }

    /** Applies pending phases; true while a lamp pulses. */
    public step(now_ms: number): boolean {
        let is_pulsing = false;
        for (const [item_id, phase] of this.phases) {
            const tower = this.tower_of(item_id);
            if (tower === undefined) continue;
            const changed = this.drawn.get(tower) !== phase;
            if (phase === 'running' || changed) {
                const stripe = tower.getObjectByName('running_stripe');
                if (stripe) {
                    stripe.visible = phase === 'running' && !this.is_reduced_motion();
                    if (stripe.visible) {
                        stripe.position.y = .078 + .017 * ((now_ms % 1200) / 1200);
                        is_pulsing = true;
                    }
                }
            }
            if (!changed && phase !== 'starting') continue;
            this.drawn.set(tower, phase);
            is_pulsing = apply_phase(tower, phase, { time_s: now_ms / 1000, is_reduced_motion: this.is_reduced_motion() }) || is_pulsing;
        }
        return is_pulsing;
    }
}

/** One re-usable faceplate on the tower stem, legible without colour or pulse. */
function draw_symbol(tower: THREE.Object3D, phase: MachinePhase): void {
    if (typeof document === 'undefined' || tower.userData.drawn_phase === phase) return;
    let plate = tower.getObjectByName('phase_plate') as THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial> | undefined;
    if (!plate) {
        const canvas = document.createElement('canvas');
        canvas.width = canvas.height = 96;
        const map = new THREE.CanvasTexture(canvas);
        map.colorSpace = THREE.SRGBColorSpace;
        plate = new THREE.Mesh(new THREE.PlaneGeometry(.04, .04), new THREE.MeshBasicMaterial({ map }));
        plate.position.set(0, .036, .011);
        plate.name = 'phase_plate';
        plate.userData.ignore_pick = true;
        tower.add(plate);
    }
    const map = plate.material.map;
    if (!map) return;
    const context = (map.image as HTMLCanvasElement).getContext('2d');
    if (!context) return;
    context.fillStyle = '#171a20';
    context.fillRect(0, 0, 96, 96);
    context.font = 'bold 72px sans-serif';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillStyle = '#fff';
    context.fillText(phase_symbol(phase), 48, 51);
    map.needsUpdate = true;
    tower.userData.drawn_phase = phase;
}
