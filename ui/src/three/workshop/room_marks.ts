// External
import * as THREE from 'three';

// Ours
import { dispose_visual } from './item_visual';
import { build_outline } from './outline';

/** What the room draws on top of things: outlines around chosen items. */
export class RoomMarks {
    private readonly outlines: THREE.Group[] = [];

    public constructor(private readonly room: THREE.Group, private readonly meshes: ReadonlyMap<string, THREE.Group>) {}

    /** The room was emptied: the marks went with it. */
    public forget(): void { this.outlines.length = 0; }

    public outline(item_ids: ReadonlyArray<string | null>, is_high_contrast: boolean): void {
        for (const outline of this.outlines.splice(0)) { this.room.remove(outline); dispose_visual(outline); }
        for (const id of new Set(item_ids)) {
            const group = id === null ? undefined : this.meshes.get(id);
            const body = group?.children.find(child => child.name !== 'label');
            if (body === undefined) continue;
            group?.updateWorldMatrix(true, true);
            const outline = build_outline(body, is_high_contrast);
            this.outlines.push(outline);
            this.room.add(outline);
        }
    }
}
