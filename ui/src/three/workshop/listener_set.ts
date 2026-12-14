/** Event listeners added together and removed together, so a scene cannot forget to remove one when it is disposed. */
export class ListenerSet {
    private readonly entries: { target: EventTarget; type: string; handler: EventListener; capture: boolean }[] = [];

    /** Adds a listener; `options` is the same as for `addEventListener`. */
    public add(target: EventTarget, type: string, handler: EventListener, options: { capture?: boolean; passive?: boolean } = {}): void {
        target.addEventListener(type, handler, options);
        this.entries.push({ target, type, handler, capture: options.capture === true });
    }

    /** Removes every listener that was added. */
    public clear(): void {
        for (const { target, type, handler, capture } of this.entries) target.removeEventListener(type, handler, capture);
        this.entries.length = 0;
    }
}
