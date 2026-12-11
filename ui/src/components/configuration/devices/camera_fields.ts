// External
import type {
    BackgroundKind, CameraDefinition, CameraLight, CameraMount, ImageSettings, Lens, LightingOverride, SensorEffect,
} from '@shared-types/generated';

// Ours
import type { DeviceField } from './device_fields';

type Choice<T> = { label: string; create: () => T; fields: DeviceField[] };
export type CameraChoices<T> = Record<string, Choice<T>>;

function number(label: string, path: string, unit = ''): DeviceField {
    return { label, path, input: 'number', ...(unit ? { unit } : {}) };
}

function vector(label: string, path: string, unit = ''): DeviceField {
    return { label, path, input: 'vector', ...(unit ? { unit } : {}) };
}

const image_defaults: ImageSettings = {
    width: 640, height: 480, msaa: 1, background: { kind: 'gradient' }, color_space: 'srgb', supersample: 1,
};

/** A default camera looks at the machine from in front of the table. */
export function new_camera(id: string, root: string): CameraDefinition {
    return {
        id, name: '', mount: camera_mounts(root).link!.create(),
        lens: camera_lenses(image_defaults).fov!.create(), image: structuredClone(image_defaults),
        enabled: true, effects: [], lighting: { kind: 'scene' },
    };
}

/** Mount definitions and the controls for each placement method. */
export function camera_mounts(root: string): CameraChoices<CameraMount> {
    const look = (): { position_mm: [number, number, number]; look_at_mm: [number, number, number]; up: [number, number, number] } =>
        ({ position_mm: [0, -400, 400], look_at_mm: [0, 0, 0], up: [0, 0, 1] });
    const look_fields = [vector('Position', 'mount/position_mm', 'mm'), vector('Target', 'mount/look_at_mm', 'mm'), vector('Up', 'mount/up')];
    return {
        link: {
            label: 'Machine link',
            create: () => ({ kind: 'link', link: root, offset: { translation: [0, -400, 400], rotation_euler_deg: [45, 0, 0] } }),
            fields: [
                { label: 'Mounted on part', path: 'mount/link', input: 'link' },
                vector('Position on that part', 'mount/offset/translation', 'mm'),
                vector('Rotation', 'mount/offset/rotation_euler_deg', '°'),
            ],
        },
        world: { label: 'World', create: () => ({ kind: 'world', ...look() }), fields: look_fields },
        machine_frame: { label: 'Machine base', create: () => ({ kind: 'machine_frame', ...look() }), fields: look_fields },
        tool_carrier: {
            label: 'Tool carrier',
            create: () => ({ kind: 'tool_carrier', offset_mm: [30, 0, 10], rotation_deg: [0, 0, 0] }),
            fields: [vector('Tool carrier offset', 'mount/offset_mm', 'mm'), vector('Rotation', 'mount/rotation_deg', '°')],
        },
        part_frame: { label: 'Workpiece frame', create: () => ({ kind: 'part_frame', ...look() }), fields: look_fields },
        orbit: {
            label: 'Orbit around target',
            create: () => ({ kind: 'orbit', target_mm: [0, 0, 0], distance_mm: 550, azimuth_deg: -90, elevation_deg: 45 }),
            fields: [
                vector('Target', 'mount/target_mm', 'mm'), number('Distance', 'mount/distance_mm', 'mm'),
                number('Azimuth', 'mount/azimuth_deg', '°'), number('Elevation', 'mount/elevation_deg', '°'),
            ],
        },
    };
}

/** Lens controls depend on how the projection was calibrated. */
export function camera_lenses(image: ImageSettings): CameraChoices<Lens> {
    const planes = { near_mm: 1, far_mm: 5000 };
    return {
        fov: {
            label: 'Perspective · field of view',
            create: () => ({ kind: 'pinhole', fov_vertical_deg: 50, ...planes }),
            fields: [number('Vertical field of view', 'lens/fov_vertical_deg', '°')],
        },
        calibrated: {
            label: 'Perspective · calibrated',
            create: () => ({
                kind: 'pinhole', ...planes, distortion: { k1: 0, k2: 0, k3: 0, p1: 0, p2: 0 },
                intrinsics: { fx: image.height, fy: image.height, cx: image.width / 2, cy: image.height / 2, skew: 0 },
            }),
            fields: [
                number('Focal length X', 'lens/intrinsics/fx', 'px'), number('Focal length Y', 'lens/intrinsics/fy', 'px'),
                number('Principal point X', 'lens/intrinsics/cx', 'px'), number('Principal point Y', 'lens/intrinsics/cy', 'px'),
                number('Skew', 'lens/intrinsics/skew', 'px'),
            ],
        },
        orthographic: {
            label: 'Orthographic · fixed scale',
            create: () => ({ kind: 'orthographic', width_mm: 300, ...planes }),
            fields: [number('Visible width', 'lens/width_mm', 'mm')],
        },
    };
}

export const CAMERA_DEPTH_FIELDS = [number('Near plane', 'lens/near_mm', 'mm'), number('Far plane', 'lens/far_mm', 'mm')];

export const CAMERA_DISTORTION_FIELDS = [
    number('Radial k1', 'lens/distortion/k1'), number('Radial k2', 'lens/distortion/k2'),
    number('Radial k3', 'lens/distortion/k3'), number('Tangential p1', 'lens/distortion/p1'),
    number('Tangential p2', 'lens/distortion/p2'),
];

export const CAMERA_LIGHTING: CameraChoices<LightingOverride> = {
    scene: { label: 'Machine scene', create: () => ({ kind: 'scene' }), fields: [] },
    camera: {
        label: 'Lights on the camera mount', create: () => ({ kind: 'camera', lights: [], ambient: 0.1 }),
        fields: [number('Ambient light', 'lighting/ambient')],
    },
    ring: {
        label: 'Ring light around the lens', create: () => ({ kind: 'ring', radius_mm: 12, intensity: 3 }),
        fields: [number('Ring radius', 'lighting/radius_mm', 'mm'), number('Ring intensity', 'lighting/intensity')],
    },
};

const LIGHT_FIELDS = [vector('Position on mount', 'position_mm', 'mm'), number('Intensity', 'intensity')];

export const CAMERA_LIGHTS: CameraChoices<CameraLight> = {
    point: {
        label: 'Point light', create: () => ({ kind: 'point', position_mm: [20, 0, 0], intensity: 1 }),
        fields: LIGHT_FIELDS,
    },
    spot: {
        label: 'Spotlight', create: () => ({ kind: 'spot', position_mm: [20, 0, 0], direction: [0, 0, -1], angle_deg: 30, intensity: 1 }),
        fields: [...LIGHT_FIELDS, vector('Direction', 'direction'), number('Cone half-angle', 'angle_deg', '°')],
    },
};

export const CAMERA_BACKGROUNDS: CameraChoices<BackgroundKind> = {
    gradient: { label: 'Gradient', create: () => ({ kind: 'gradient' }), fields: [] },
    solid: { label: 'Solid colour', create: () => ({ kind: 'solid', rgb: [0.024, 0.031, 0.045] }), fields: [vector('Linear RGB', 'image/background/rgb')] },
    transparent: { label: 'Transparent', create: () => ({ kind: 'transparent' }), fields: [] },
};

export const CAMERA_EFFECTS: CameraChoices<SensorEffect> = {
    exposure: {
        label: 'Exposure and gamma', create: () => ({ kind: 'exposure', stops: 0, gamma: 1 }),
        fields: [number('Exposure', 'stops', 'stops'), number('Gamma', 'gamma')],
    },
    gaussian_blur: {
        label: 'Gaussian blur', create: () => ({ kind: 'gaussian_blur', sigma_px: 1 }),
        fields: [number('Blur sigma', 'sigma_px', 'px')],
    },
    noise: {
        label: 'Shot and read noise', create: () => ({ kind: 'noise', shot: 0, read: 0.01, seed: 1 }),
        fields: [number('Shot noise', 'shot'), number('Read noise', 'read'), number('Seed', 'seed')],
    },
    vignette: {
        label: 'Vignette', create: () => ({ kind: 'vignette', strength: 0.25 }),
        fields: [number('Strength', 'strength')],
    },
    chromatic_aberration: {
        label: 'Chromatic aberration', create: () => ({ kind: 'chromatic_aberration', strength_px: 1 }),
        fields: [number('Channel displacement', 'strength_px', 'px')],
    },
};
