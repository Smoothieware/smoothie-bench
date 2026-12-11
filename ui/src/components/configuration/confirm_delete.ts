// Ours
import { read_preference } from '../../services/local_preferences';

/** Whether this viewer wants to be asked before a machine is deleted (yes unless switched off). */
export function is_delete_confirmed(): boolean {
    return read_preference('confirm_destructive', (v: unknown): v is boolean => typeof v === 'boolean') ?? true;
}
