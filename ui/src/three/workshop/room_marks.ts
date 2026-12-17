// External
import * as THREE from 'three';

// Ours
import { dispose_visual } from './item_visual';
import { build_outline } from './outline';

/** What the room draws on top of things: outlines around chosen items. */
export class RoomMarks {
    private readonly outlines = new Map<string, { mesh: THREE.Group; key: string }>();

    public constructor(private readonly room: THREE.Group, private readonly meshes: ReadonlyMap<string, THREE.Group>) {}

    /** The room was emptied: the marks went with it. */
    public forget(): void { this.outlines.clear(); }

    /** The machine's hover mask follows the actual actionable region. Reserve its box for selection. */
    public outline(item_ids: readonly (string | null)[], contrast: boolean, hover: string | null): void {
        const selected = new Set(item_ids);
        const wanted = new Set([...selected, hover]);
        for (const [id, mark] of this.outlines) {
            if (wanted.has(id) && this.meshes.has(id)) continue;
            this.room.remove(mark.mesh);
            dispose_visual(mark.mesh);
            this.outlines.delete(id);
        }
        for (const id of wanted) {
            if (!id) continue;
            const body = this.meshes.get(id)?.children.find(child => child.name !== 'label');
            if (!body) continue;
            body.updateWorldMatrix(true, true);
            const thin = !selected.has(id);
            const key = [contrast, thin, ...body.matrixWorld.elements].join('/');
            const old = this.outlines.get(id);
            if (old?.key === key) continue;
            if (old) { this.room.remove(old.mesh); dispose_visual(old.mesh); }
            const mesh = build_outline(body, contrast, thin);
            this.outlines.set(id, { mesh, key });
            this.room.add(mesh);
        }
    }
}
