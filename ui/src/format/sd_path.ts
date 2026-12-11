/** A card path as a URL path: each folder and file name encoded, the slashes kept. */
export function encoded_path(path: string): string {
    return path.split('/').filter(part => part !== '').map(encodeURIComponent).join('/');
}

/** The folder names leading to a folder, each with its own path. */
export function breadcrumbs(folder: string): { name: string; path: string }[] {
    const parts = folder.split('/').filter(part => part !== '');
    return parts.map((name, index) => ({ name, path: parts.slice(0, index + 1).join('/') }));
}

/** A name inside a folder. */
export function inside(folder: string, name: string): string {
    return folder === '' ? name : `${folder}/${name}`;
}
