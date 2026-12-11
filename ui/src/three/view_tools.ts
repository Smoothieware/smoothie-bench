// External
import { AxesHelper, Box3, Box3Helper, BufferGeometry, Color, Float32BufferAttribute, LineBasicMaterial, LineSegments, Vector3 } from 'three';
import type { CameraDefinition } from '@shared-types/generated';

/** How far in front of the camera its view outline is drawn, mm. */
const FRUSTUM_DEPTH_MM = 150;

/** Where a camera that does not ride on a moving part stands, in the machine frame (the renderer's orbit convention). */
function placement(camera: CameraDefinition): { eye: Vector3; target: Vector3; up: Vector3 } | null {
    const mount = camera.mount;
    if ('look_at_mm' in mount) return { eye: new Vector3(...mount.position_mm), target: new Vector3(...mount.look_at_mm), up: new Vector3(...mount.up) };
    if (mount.kind !== 'orbit') return null;
    const azimuth = (mount.azimuth_deg * Math.PI) / 180;
    const elevation = (mount.elevation_deg * Math.PI) / 180;
    const target = new Vector3(...mount.target_mm);
    const eye = new Vector3(Math.cos(azimuth) * Math.cos(elevation), Math.sin(azimuth) * Math.cos(elevation), Math.sin(elevation))
        .multiplyScalar(mount.distance_mm).add(target);
    const up = new Vector3(-Math.cos(azimuth) * Math.sin(elevation), -Math.sin(azimuth) * Math.sin(elevation), Math.cos(elevation));
    return { eye, target, up };
}

/** Line segments (pairs of machine-frame points) outlining what a camera with a stated position sees; null when its mount follows a link. */
export function frustum_segments(camera: CameraDefinition): Vector3[] | null {
    const placed = placement(camera);
    if (!placed) return null;
    const { eye, target } = placed;
    const forward = target.clone().sub(eye).normalize();
    const right = forward.clone().cross(placed.up).normalize();
    const up = right.clone().cross(forward);
    const aspect = camera.image.width / camera.image.height;
    const lens = camera.lens;
    const half_height = lens.kind === 'orthographic' ? lens.width_mm / aspect / 2
        : FRUSTUM_DEPTH_MM * Math.tan(((lens.fov_vertical_deg ?? 45) * Math.PI) / 360);
    const centre = eye.clone().addScaledVector(forward, FRUSTUM_DEPTH_MM);
    const corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([x, y]) =>
        centre.clone().addScaledVector(right, x! * half_height * aspect).addScaledVector(up, y! * half_height));
    return corners.flatMap((corner, index) => [eye, corner, corner, corners[(index + 1) % 4]!]);
}

/** The outline as one drawable object. */
export function frustum_lines(segments: readonly Vector3[]): LineSegments {
    const geometry = new BufferGeometry();
    geometry.setAttribute('position', new Float32BufferAttribute(segments.flatMap(point => point.toArray()), 3));
    return new LineSegments(geometry, new LineBasicMaterial({ color: 0xffc857 }));
}

/** The X, Y and Z travel of a definition as a box in the machine frame; null unless all three are present. */
export function travel_box(axes: readonly { axis_id: string; min: number; max: number }[]): Box3 | null {
    const found = ['x', 'y', 'z'].map(letter => axes.find(axis => axis.axis_id.toLowerCase() === letter));
    const [x, y, z] = found;
    return x && y && z ? new Box3(new Vector3(x.min, y.min, z.min), new Vector3(x.max, y.max, z.max)) : null;
}

/** Drawable overlays of the machine frame: the travel box and the origin's axes (red X, green Y, blue Z). */
export function travel_lines(box: Box3): Box3Helper {
    return new Box3Helper(box, new Color(0x5fb3ff));
}

export function origin_axes(): AxesHelper {
    return new AxesHelper(60);
}
