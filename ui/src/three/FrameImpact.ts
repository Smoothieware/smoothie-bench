// External
import { BoxGeometry, Group, InstancedMesh, MeshBasicMaterial, Object3D } from 'three';

// Ours
import { frame_contact } from './frame_contact';
import type { KinematicTreeDefinition, MachineStateView } from '@shared-types/generated';

const COUNT = 32;
const BURST_MS = 490;

/** One reusable spray of hot chips per machine. Coordinates are machine-local millimetres. */
export class FrameImpact {
    private spray: InstancedMesh<BoxGeometry, MeshBasicMaterial> | null = null;
    private readonly chip = new Object3D();
    private last_us: number | null = null;
    private started_ms = -Infinity;
    private readonly reduced = typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches;

    /** Attach only while active so idle models keep their original picking and framing bounds. */
    public constructor(private readonly root: Group, private readonly tree?: KinematicTreeDefinition) {}

    /** Share the same event source in Simulation and the workshop. */
    public sample(machine: MachineStateView): boolean {
        const { frame_impact_us: impact_us, sim_time_us: sim_us, impact_joint: joint } = machine;
        if (impact_us == null) { this.last_us = null; return false; }
        if (!this.tree || joint == null || impact_us === this.last_us || sim_us - impact_us > 600_000) return false;
        const contact = frame_contact(this.tree, { joint, positive: machine.impact_positive, values: machine.joint_values });
        return contact !== null && this.observe({ impact_us, sim_us, contact });
    }

    /** A repeated snapshot or a frozen simulation must not restart a burst. */
    public observe(sample: { impact_us: number | null; sim_us: number; contact: readonly [number, number, number] }): boolean {
        const { impact_us, sim_us, contact } = sample;
        if (impact_us === this.last_us) return false;
        this.last_us = impact_us;
        if (impact_us === null || sim_us < impact_us || sim_us - impact_us > 600_000) return false;
        if (!this.spray) {
            this.spray = new InstancedMesh(new BoxGeometry(1, 1, 1), new MeshBasicMaterial({ color: 0xffba39, toneMapped: false }), COUNT);
            this.spray.name = 'frame-impact';
            this.spray.frustumCulled = false;
            this.spray.raycast = () => {};
        }
        if (!this.spray.parent) this.root.add(this.spray);
        this.spray.position.set(...contact);
        // A sustained stall can arrive at every display frame. Let each spray expand.
        const now = performance.now();
        if (now - this.started_ms >= 230) this.started_ms = now;
        return true;
    }

    /** Stagger ballistic trails and damp the shake without feeding it into the physical pose. */
    public advance(now_ms: number): boolean {
        if (!this.spray?.parent) return false;
        const age = Math.max(0, now_ms - this.started_ms);
        if (age >= BURST_MS) {
            this.spray.removeFromParent();
            this.root.position.set(0, 0, 0);
            this.root.updateMatrix();
            return true;
        }
        const kick = this.reduced ? 0 : 5 * Math.exp(-age / 155);
        this.root.position.set(kick * Math.sin(age * 0.13), kick * Math.cos(age * 0.17), kick * Math.sin(age * 0.21));
        this.root.updateMatrix();
        for (let i = 0; i < COUNT; i += 1) {
            const angle = i * 2.4;
            const t = Math.max(0, age + 50 - i % 8 * 12) / 1000;
            const speed = 260 + i % 7 * 85;
            const rise = 350 + i % 5 * 135;
            const width = Math.max(0, 1 - t / 0.4) * 7;
            this.chip.position.set(Math.cos(angle) * speed * t, Math.sin(angle) * speed * t, t * (rise - 1500 * t));
            this.chip.rotation.set(0, Math.atan2(speed, rise - 3000 * t), angle, 'ZYX');
            this.chip.scale.set(width, width, width * 6);
            this.chip.updateMatrix();
            this.spray.setMatrixAt(i, this.chip.matrix);
        }
        this.spray.instanceMatrix.needsUpdate = true;
        return true;
    }

    /** Release the instance buffer as well as the shared chip geometry and material. */
    public dispose(): void {
        this.spray?.removeFromParent();
        this.spray?.geometry.dispose();
        this.spray?.material.dispose();
        this.spray?.dispose();
        this.spray = null;
    }
}
