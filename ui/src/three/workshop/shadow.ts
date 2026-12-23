/** The light outline of a thing's own shape, as lit straight from above (or, for the pegboard, from the front). */
import * as THREE from 'three';

export type View = 'top' | 'front';

export type Triangle = [number, number, number, number, number, number];

/** The triangles of a thing's body seen along one axis, in its own frame: x then z (top) or x then y (front). */
export function silhouette(group: THREE.Object3D, view: View): Triangle[] {
    group.updateWorldMatrix(true, true);
    const inverse = group.matrixWorld.clone().invert();
    const triangles: Triangle[] = [];
    const corner = new THREE.Vector3();
    group.traverse(node => {
        // Labels are sprites, and hangers and lights are not part of the thing's shape.
        if (!(node instanceof THREE.Mesh) || ['hanger', 'stack_light', 'control_panel'].some(name => node.name === name || node.parent?.name === name)) return;
        const geometry = node.geometry as THREE.BufferGeometry;
        const position = geometry.getAttribute('position');
        const matrix = inverse.clone().multiply(node.matrixWorld);
        const count = geometry.index?.count ?? position.count;
        for (let first = 0; first + 2 < count; first += 3) {
            const triangle: number[] = [];
            for (let i = first; i < first + 3; i += 1) {
                corner.fromBufferAttribute(position, geometry.index?.getX(i) ?? i).applyMatrix4(matrix);
                triangle.push(corner.x, view === 'top' ? corner.z : corner.y);
            }
            triangles.push(triangle as Triangle);
        }
    });
    return triangles;
}

const TEXELS = 512;
/** Width of the bright rim, the same on a small block and a large mill. */
const RIM_M = 0.007;

/** The union of the triangles painted as a faint fill with a bright rim; null where there is no 2D canvas. */
function paint(triangles: readonly Triangle[], min: THREE.Vector2, span: THREE.Vector2, is_up_flipped: boolean): HTMLCanvasElement | null {
    const scale = TEXELS / (Math.max(span.x, span.y) + 4 * RIM_M);
    const rim = RIM_M * scale;
    const canvas = (): HTMLCanvasElement => {
        const made = document.createElement('canvas');
        made.width = Math.ceil((span.x + 4 * RIM_M) * scale);
        made.height = Math.ceil((span.y + 4 * RIM_M) * scale);
        return made;
    };
    const solid = canvas();
    const out = canvas();
    const pen = solid.getContext('2d');
    const brush = out.getContext('2d');
    if (pen === null || brush === null) return null;
    pen.fillStyle = pen.strokeStyle = '#ffffff';
    pen.lineWidth = 1.5; // Closes the seams between neighbouring triangles.
    const px = (x: number): number => (x - min.x) * scale + 2 * rim;
    const py = (v: number): number => (is_up_flipped ? min.y + span.y - v : v - min.y) * scale + 2 * rim;
    for (const [ax, ay, bx, by, cx, cy] of triangles) {
        pen.beginPath();
        pen.moveTo(px(ax), py(ay));
        pen.lineTo(px(bx), py(by));
        pen.lineTo(px(cx), py(cy));
        pen.closePath();
        pen.fill();
        pen.stroke();
    }
    if (!is_up_flipped) {
        brush.filter = `blur(${Math.max(1, rim / 3)}px)`;
        brush.drawImage(solid, 0, 0);
        return out;
    }
    for (let step = 0; step < 16; step += 1) {
        const angle = (step / 16) * Math.PI * 2;
        brush.drawImage(solid, Math.cos(angle) * rim, Math.sin(angle) * rim);
    }
    brush.globalCompositeOperation = 'destination-out';
    brush.drawImage(solid, 0, 0);
    brush.globalCompositeOperation = 'source-over';
    brush.globalAlpha = 0.36;
    brush.drawImage(solid, 0, 0);
    return out;
}

/** A flat mesh of that shape, centred on the thing's origin; lie it at the height it should be seen on. */
export function build_shadow(group: THREE.Object3D, view: View): THREE.Mesh {
    const triangles = silhouette(group, view);
    const bounds = new THREE.Box2();
    for (const [ax, ay, bx, by, cx, cy] of triangles) for (const [x, y] of [[ax, ay], [bx, by], [cx, cy]] as const) bounds.expandByPoint(new THREE.Vector2(x, y));
    if (triangles.length === 0) bounds.set(new THREE.Vector2(-0.05, -0.05), new THREE.Vector2(0.05, 0.05));
    const span = bounds.getSize(new THREE.Vector2());
    const picture = paint(triangles, bounds.min, span, view === 'front');
    const material = new THREE.MeshBasicMaterial({ color: view === 'top' ? 0x141512 : 0xffffff, transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2 });
    if (picture === null) material.opacity = 0.3;
    else material.map = new THREE.CanvasTexture(picture);
    const plane = new THREE.PlaneGeometry(span.x + 4 * RIM_M, span.y + 4 * RIM_M);
    const middle = bounds.getCenter(new THREE.Vector2());
    if (view === 'top') plane.rotateX(-Math.PI / 2).translate(middle.x, 0, middle.y);
    else plane.translate(middle.x, middle.y, 0);
    const mesh = new THREE.Mesh(plane, material);
    mesh.name = 'drop_shadow';
    mesh.raycast = () => {};
    mesh.renderOrder = 3;
    return mesh;
}

/** Frees the outline's picture and shape. */
export function dispose_shadow(shadow: THREE.Mesh): void {
    const material = shadow.material as THREE.MeshBasicMaterial;
    material.map?.dispose();
    material.dispose();
    shadow.geometry.dispose();
}

/** White where it can go, red where it cannot. */
export function tint_shadow(shadow: THREE.Mesh, is_ok: boolean): void {
    (shadow.material as THREE.MeshBasicMaterial).color.setHex(is_ok ? 0xffffff : 0xff5a4f);
}
