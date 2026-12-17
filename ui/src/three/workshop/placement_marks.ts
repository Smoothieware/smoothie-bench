import * as THREE from 'three';
import type { Guides } from '../../workshop/placement_guides';

/** One reusable receiver-plane decal. The invalid cross remains visible without colour. */
export class PlacementMarks {
    public readonly mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
    private readonly canvas = document.createElement('canvas');
    private readonly texture: THREE.CanvasTexture;
    private previous = '';

    public constructor(private readonly width: number, private readonly depth: number) {
        this.canvas.width = 512;
        this.canvas.height = 512;
        this.texture = new THREE.CanvasTexture(this.canvas);
        // The contour occupies 468 of the texture's 512 pixels on each axis.
        // Match its centre line to the physical edge, even on a narrow tool.
        this.mesh = new THREE.Mesh(new THREE.PlaneGeometry(width * 512 / 468, depth * 512 / 468),
            new THREE.MeshBasicMaterial({ map: this.texture, transparent: true, depthWrite: false, side: THREE.DoubleSide }));
        this.mesh.geometry.rotateX(-Math.PI / 2);
        this.mesh.renderOrder = 5;
        this.mesh.name = 'drop_shadow';
        this.mesh.raycast = () => {};
    }

    /** Redraw only on state changes. Ticks stay aligned with the receiver axes. */
    public show(at: THREE.Vector3, angle: number, valid: boolean, guides: Guides): void {
        this.mesh.position.copy(at);
        this.mesh.position.y += 0.003;
        this.mesh.rotation.y = angle;
        const key = [valid, !!guides.x, !!guides.y, angle].join('/');
        if (key === this.previous) return;
        this.previous = key;
        const ctx = this.canvas.getContext('2d');
        if (!ctx) return;
        ctx.clearRect(0, 0, 512, 512);
        ctx.beginPath();
        ctx.rect(22, 22, 468, 468);
        if (!valid) {
            ctx.moveTo(22, 22); ctx.lineTo(490, 490);
            ctx.moveTo(22, 490); ctx.lineTo(490, 22);
        }
        ctx.setLineDash(valid ? [] : [32, 16]);
        ctx.strokeStyle = '#171a20';
        ctx.lineWidth = 15;
        ctx.stroke();
        ctx.strokeStyle = valid ? '#fff4bd' : '#ff695e';
        ctx.lineWidth = 8;
        ctx.stroke();
        if (valid) {
            ctx.save();
            ctx.translate(256, 256);
            // Project the receiver axes back into the non-square decal. A texture
            // rotation alone would skew the alignment ticks on long objects.
            const tick = (dx: number, dz: number): void => {
                const x = dx / this.width, y = dz / this.depth;
                const reach = 229 * Math.hypot(x, y) / Math.max(Math.abs(x), Math.abs(y));
                ctx.save();
                ctx.rotate(Math.atan2(y, x));
                for (const sign of [-1, 1]) ctx.fillRect(sign * reach - 32, -9, 64, 18);
                ctx.restore();
            };
            ctx.fillStyle = '#62ffe1';
            if (guides.x) tick(-Math.sin(angle), Math.cos(angle));
            if (guides.y) tick(Math.cos(angle), Math.sin(angle));
            ctx.restore();
        }
        this.texture.needsUpdate = true;
    }

    /** Only the decal owns these resources. */
    public dispose(): void {
        this.mesh.removeFromParent();
        this.texture.dispose();
        this.mesh.material.dispose();
        this.mesh.geometry.dispose();
    }
}
