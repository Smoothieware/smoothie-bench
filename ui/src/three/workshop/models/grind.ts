// External
import * as THREE from 'three';

// Ours
import { cached } from './kit';

const PI = Math.PI;

interface Grind {
    radius: number;
    length: number;
    teeth: number;
    turns: number;
    tip?: string;
    compression?: boolean;
    serrated?: boolean;
    pitch?: number;
    tap?: boolean;
    tapered?: boolean;
}

/** Sweep a land, relieved back and concave gullet, with the cutting lip
 * directly on the envelope. The section rotates as a unit so even thin
 * lands stay continuous along the helix. There is no enclosing cylinder. */
export function ground_body(spec: Grind): THREE.BufferGeometry {
    return cached('ground:' + JSON.stringify(spec), () => {
        const { radius, length, teeth, turns, tip } = spec;
        const corner = tip === 'ball' ? radius : tip === 'bull' ? radius * 0.18 : 0;
        const root = teeth > 4 ? 0.78 : teeth > 2 ? 0.61 : 0.45;
        const section = [[0,1],[0.045,1],[0.11,0.98],[0.2,0.92],[0.31,0.83],
            [0.46,root+0.07],[0.62,root],[0.74,root],[0.85,root+0.05],[0.93,root+0.16],[0.98,0.92]] as const;
        const around = teeth * section.length;
        const rows = Math.max(spec.pitch ? Math.ceil(length/spec.pitch*10) : spec.serrated ? 96 : 12, Math.ceil(Math.abs(turns) * 28));
        const count = rows + (corner ? 10 : 0);
        const xyz: number[] = [], indices: number[] = [];
        for (let j = 0; j <= count; j++) {
            const angle = Math.max(j - rows, 0) * PI / 20;
            const y = Math.min(1, j / rows) * (length - corner) + corner * Math.sin(angle);
            const t = y / length;
            const phase = turns * 2 * PI * (spec.compression ? Math.abs(t - 0.72) : t);
            const outer = tip === 'centre' ? Math.min(radius, Math.max(radius*0.375,radius-y/Math.sqrt(3)),length-y) : radius - corner * (1 - Math.cos(angle)) + (spec.tapered ? (length - y) * 0.075 : 0);
            for (let i = 0; i < around; i++) {
                const [u, ratio] = section[i % section.length]!;
                const tooth = Math.floor(i / section.length);
                const theta = (tooth + u) * 2 * PI / teeth - phase;
                const notch = spec.serrated ? 0.04 * (1 + Math.cos(t * PI * 24 + tooth * PI / 2)) : 0;
                // Taps lead the thread helically. A thread mill has discrete rings of teeth.
                const cycle = spec.pitch ? y/spec.pitch + (spec.tap ? theta/(2*PI) : 0) : 0;
                const depth = spec.pitch ? spec.pitch*0.56*Math.min(1,2.4*Math.abs(cycle-Math.round(cycle))) : 0;
                const lead = spec.tap && spec.pitch ? Math.max(0,3*spec.pitch-length+y)*0.12 : 0;
                const r = (outer-depth-lead) * (1 - Math.min(1, t * 10) * (1 - ratio + notch));
                xyz.push(r * Math.cos(theta), y, r * Math.sin(theta));
                if (!j) continue;
                const p = (j - 1) * around + i;
                const q = (j - 1) * around + (i + 1) % around;
                indices.push(p,p+around,q, q,p+around,q+around);
            }
        }
        // Separate end normals preserve the sharp end edge.
        const end = xyz.length / 3;
        xyz.push(...xyz.slice(-around * 3), 0,length,0);
        for (let i = 0; i < around; ++i) indices.push(end + around, end + (i+1)%around, end + i);
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute('position', new THREE.Float32BufferAttribute(xyz, 3));
        geometry.setIndex(indices);
        geometry.computeVertexNormals();
        return geometry;
    });
}
