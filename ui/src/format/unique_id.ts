/** A random identity. `crypto.randomUUID` is missing when the bench is opened over plain HTTP from another computer. */
export function unique_id(): string {
    return [...crypto.getRandomValues(new Uint32Array(4))].map(part => part.toString(16).padStart(8, '0')).join('');
}
