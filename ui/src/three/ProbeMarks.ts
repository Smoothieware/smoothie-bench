// External
import { BufferGeometry, Group, Line, LineBasicMaterial, Mesh, MeshBasicMaterial, SphereGeometry, Vector3 } from 'three';

// Ours
import type { ProbeResult } from '@shared-types/generated';

const PALETTE = [0xffb347, 0x77dd77, 0xcfa0ff, 0xff7f7f, 0xf4e65c, 0x7fd8c8] as const;
/** Colour of contacts that did not hit workpiece material. */
export const NO_MATERIAL_COLOUR = 0x41c8ed;
const NORMAL_LENGTH_MM = 5;
const MARK_LIMIT = 256;

/** A stable colour for a stock material name. */
export function material_colour(material: string | null | undefined): number {
    if (material == null) return NO_MATERIAL_COLOUR;
    let hash = 0;
    for (const character of material) hash = (hash * 31 + (character.codePointAt(0) ?? 0)) >>> 0;
    return PALETTE[hash % PALETTE.length] ?? NO_MATERIAL_COLOUR;
}

/**
 * Probe contact marks in the part frame: a sphere coloured by material, a line to the probe's reference
 * position and, where the contact has a surface normal, a short stick along it.
 */
export class ProbeMarks {
    public readonly group = new Group();
    private readonly sphere = new SphereGeometry(1, 12, 8);
    private readonly materials = new Map<number, { fill: MeshBasicMaterial; line: LineBasicMaterial }>();

    /** Replaces the marks with the latest contacts. Endstop rows are in the machine frame and get no mark. */
    public sync(results: readonly ProbeResult[]): void {
        this.clear();
        for (const contact of results.filter(result => result.is_contact && result.source !== 'endstop').slice(-MARK_LIMIT)) {
            const { fill, line } = this.paint(material_colour(contact.material));
            const marker = new Mesh(this.sphere, fill);
            marker.position.set(...contact.position_mm);
            this.group.add(marker);
            if (contact.sensor_position_mm != null) {
                const ends = [new Vector3(...contact.position_mm), new Vector3(...contact.sensor_position_mm)];
                this.group.add(new Line(new BufferGeometry().setFromPoints(ends), line));
            }
            if (contact.normal == null) continue;
            const end = new Vector3(...contact.normal).multiplyScalar(NORMAL_LENGTH_MM);
            const stick = new Line(new BufferGeometry().setFromPoints([new Vector3(), end]), line);
            stick.position.copy(marker.position);
            this.group.add(stick);
        }
    }

    public dispose(): void {
        this.clear();
        this.group.removeFromParent();
        this.sphere.dispose();
        for (const { fill, line } of this.materials.values()) {
            fill.dispose();
            line.dispose();
        }
        this.materials.clear();
    }

    private clear(): void {
        for (const child of this.group.children) if (child instanceof Line) child.geometry.dispose();
        this.group.clear();
    }

    private paint(colour: number): { fill: MeshBasicMaterial; line: LineBasicMaterial } {
        let paint = this.materials.get(colour);
        if (paint === undefined) {
            paint = { fill: new MeshBasicMaterial({ color: colour }), line: new LineBasicMaterial({ color: colour }) };
            this.materials.set(colour, paint);
        }
        return paint;
    }
}
