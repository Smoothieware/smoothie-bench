/** A contract word such as `pick_and_place` as `pick and place`. */
export function words(value: string): string {
    return value.replaceAll('_', ' ');
}

/** An RFC 3339 time as `YYYY-MM-DD HH:mm:ss` in local time; the input itself when it is not a time. */
export function local_time(value: string): string {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) {
        return value;
    }
    const two = (part: number): string => String(part).padStart(2, '0');
    return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} `
        + `${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`;
}
