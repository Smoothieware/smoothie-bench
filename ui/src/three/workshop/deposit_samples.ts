import * as THREE from 'three';
import type { TileColumn } from '../../format/tile_columns';
import { STAGE_LAYER } from './stage_focus';

/** Retain subpixel roads when adjacent rays miss the material and cannot form a triangle.
 * Each point is a measured, finite top sample in part coordinates, never a commanded tool path. */
export class DepositSamples {
    private readonly columns = new Map<string, THREE.Points>();
    private readonly material = new THREE.PointsMaterial({ size: 1.65, sizeAttenuation: false, color: 0xfff5df });

    public constructor(private readonly root: THREE.Group) {}

    /** Points supplement sparse tiles only. Dense areas are already continuous surfaces. */
    public update(key: string, column: TileColumn | null): void {
        const old = this.columns.get(key);
        if (old) {
            old.removeFromParent();
            old.geometry.dispose();
            this.columns.delete(key);
        }
        if (!column) return;
        const positions: number[] = [];
        for (let i = 0; i < column.top.length; i++) {
            const z = column.top[i];
            if (z === undefined || !Number.isFinite(z)) continue;
            if (positions.length >= column.top.length) return;
            positions.push(column.origin_x_mm + i % column.width * column.pitch_mm,
                column.origin_y_mm + Math.floor(i / column.width) * column.pitch_mm, z);
        }
        if (!positions.length) return;
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
        const points = new THREE.Points(geometry, this.material);
        points.layers.enable(STAGE_LAYER);
        this.columns.set(key, points);
        this.root.add(points);
    }

    /** An inventory replacement invalidates every old sample. */
    public clear(): void { for (const key of this.columns.keys()) this.update(key, null); }

    /** Release the shared point material on leaving Machine View. */
    public dispose(): void { this.clear(); this.material.dispose(); }
}
