/** Simulated time as `h:mm:ss.s`. */
export function duration_text(duration_us: number): string {
    const tenths = Math.round(duration_us / 100_000);
    const hours = Math.floor(tenths / 36_000);
    const minutes = Math.floor(tenths / 600) % 60;
    const seconds = ((tenths % 600) / 10).toFixed(1).padStart(4, '0');
    return `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`;
}

/** What is wrong with a recording, or nothing. */
export function recording_flags(item: { is_truncated: boolean; is_lossy: boolean }): string {
    return [item.is_truncated ? 'cut short' : '', item.is_lossy ? 'entries dropped' : ''].filter(Boolean).join(', ');
}

/** The recording name an uploaded file gets: its file name reduced to the allowed characters. */
export function upload_name(file_name: string): string {
    const stem = file_name.replace(/\.sbrec(\.zst)?$/i, '');
    return stem.replace(/[^A-Za-z0-9_.-]+/g, '_').replace(/^\.+/, '').slice(0, 64) || 'upload';
}

/** A file size; small files are shown in KiB. */
export function size_text(bytes: number): string {
    return bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KiB` : `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
}
