// Ours
import type { Services } from '../services';

/** Ten minutes: replaying a long journal on a busy machine takes several. */
const ATTEMPTS = 600;

/**
 * Waits while a simulator session is still starting (it replays its journal then and answers workpiece requests with
 * 503). Returns as soon as it is past that, or cannot be asked; the request that follows reports its own failure.
 */
export async function session_ready(services: Pick<Services, 'api'>, session_id: string, pause_ms = 1000): Promise<void> {
    for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
        const session = await services.api.get_session(session_id);
        if (!session.is_ok || session.value.state !== 'starting') return;
        await new Promise(resolve => setTimeout(resolve, pause_ms));
    }
}
