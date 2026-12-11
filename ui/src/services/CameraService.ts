// Ours
import type { CameraDefinition, CameraInfo } from '@shared-types/generated';
import type { ApiService } from './ApiService';
import { is_array_of, is_record } from './guards';
import type { ServiceResult } from './result';

export type { CameraInfo } from '@shared-types/generated';

/** Checks the expanded camera definition returned by the machine camera API. */
function is_camera(value: unknown): value is CameraDefinition {
    return is_record(value) && typeof value.id === 'string' && typeof value.name === 'string'
        && typeof value.enabled === 'boolean' && Array.isArray(value.effects)
        && is_record(value.mount) && typeof value.mount.kind === 'string'
        && is_record(value.lens) && (value.lens.kind === 'pinhole' || value.lens.kind === 'orthographic')
        && is_record(value.image) && Number.isInteger(value.image.width) && Number.isInteger(value.image.height)
        && is_record(value.lighting);
}

/** Checks a finite vector with the expected dimensionality. */
function is_vector(value: unknown, length: number): value is number[] {
    return Array.isArray(value) && value.length === length && value.every(item => Number.isFinite(item));
}

/** Checks a square row-major finite matrix. */
function is_matrix(value: unknown, size: number): value is number[][] {
    return Array.isArray(value) && value.length === size && value.every(row => is_vector(row, size));
}

/** Checks the calibrated camera information returned by the renderer. */
function is_camera_info(value: unknown): value is CameraInfo {
    return is_record(value) && is_vector(value.size, 2) && is_matrix(value.K, 3)
        && is_matrix(value.T_world_camera, 4)
        && typeof value.near_mm === 'number' && typeof value.far_mm === 'number'
        && is_record(value.projection) && (value.projection.kind === 'pinhole' || value.projection.kind === 'orthographic')
        && is_vector(value.rotation_quaternion, 4) && is_matrix(value.rotation_matrix, 3)
        && (value.distortion === null || is_record(value.distortion)) && is_camera(value.definition);
}

/** The machine camera API and URLs for browser-native image transfer. */
export class CameraService {
    /** Use the existing API transport for typed requests and retry policy. */
    public constructor(private readonly api: ApiService) {}

    /** Lists current camera definitions. */
    public list(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<CameraDefinition[]>> {
        return this.api.request({
            method: 'GET', path: this.path(machine_id), signal,
            guard: (value): value is CameraDefinition[] => is_array_of(value, is_camera),
        });
    }

    /** Retrieves the projection and camera pose of the latest published state. */
    public info(
        options: { machine_id: string; camera_id: string; signal?: AbortSignal },
    ): Promise<ServiceResult<CameraInfo>> {
        return this.api.request({
            method: 'GET', path: `${this.path(options.machine_id, options.camera_id)}/info`,
            guard: is_camera_info, signal: options.signal,
        });
    }

    /** Builds a PNG or a bounded-rate preview URL. */
    public image_url(options: { machine_id: string; camera_id: string; output: 'preview' | 'png'; fps?: number }): string {
        const file = options.output === 'preview' ? `stream.mjpg?fps=${options.fps ?? 2}&resolution=now` : 'render.png';
        return this.api.url_for(`${this.path(options.machine_id, options.camera_id)}/${file}`);
    }

    /** Requests one PNG using the unsaved camera definition without changing the saved camera. */
    public preview(options: {
        machine_id: string; camera: CameraDefinition; signal?: AbortSignal;
    }): ReturnType<ApiService['post_bytes']> {
        return this.api.post_bytes({
            path: `${this.path(options.machine_id)}/preview?resolution=now`,
            body: options.camera, signal: options.signal, accept: 'image/png',
        });
    }

    /** The path of either the camera collection or a named camera. */
    private path(machine_id: string, camera_id?: string): string {
        const collection = `/machines/${encodeURIComponent(machine_id)}/cameras`;
        return camera_id === undefined ? collection : `${collection}/${encodeURIComponent(camera_id)}`;
    }
}
