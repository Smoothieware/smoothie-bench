// Ours
import type { ApiService } from '../services/ApiService';

/** The server's camera list, as far as the webcam needs it. */
function is_camera_list(value: unknown): value is { id: string }[] {
    return Array.isArray(value) && value.every(row => typeof (row as { id?: unknown }).id === 'string');
}

/** The first camera a machine defines; null when it defines none or the list cannot be read. */
export async function first_camera_id(api: ApiService, machine_id: string): Promise<string | null> {
    const answer = await api.request({ method: 'GET', path: `/machines/${encodeURIComponent(machine_id)}/cameras`, guard: is_camera_list });
    return answer.is_ok ? answer.value[0]?.id ?? null : null;
}

/**
 * The still picture of a camera. The server refuses unknown parameters, so `stamp` is folded into the render
 * timeout (30 to 40 s) to make each request a new address and therefore a new picture.
 */
export function camera_image_path(machine_id: string, camera_id: string, stamp: number): string {
    return `/machines/${encodeURIComponent(machine_id)}/cameras/${encodeURIComponent(camera_id)}/render.png?size=480x320&resolution=now&timeout_ms=${8_000 + (stamp % 2_000)}`;
}
