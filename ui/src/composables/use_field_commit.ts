// External
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue';
import type { ComputedRef, Ref } from 'vue';

/** How a control's changes reach the definition. */
export type CommitKind = 'toggle' | 'select' | 'text' | 'number' | 'large_text';

/** Quiet time before a change is committed, per kind. */
export const COMMIT_DELAY_MS: Record<CommitKind, number> = {
    toggle: 0, select: 0, text: 600, number: 600, large_text: 1000,
};

/** A control's value while it is being typed. */
export interface FieldCommit<T> {
    /** What the control shows. */
    draft: ComputedRef<T>;
    is_pending: Readonly<Ref<boolean>>;
    /** The control changed. */
    set: (value: T) => void;
    /** Commit now (blur, Enter). */
    flush: () => void;
}

/** Commits at once or after a pause; a pending value is committed when the control goes away. */
export function use_field_commit<T>(parameters: {
    kind: CommitKind; model: () => T; on_commit: (value: T) => void;
}): FieldCommit<T> {
    const is_pending = ref(false);
    const typed = shallowRef<T>();
    let timer: ReturnType<typeof setTimeout> | null = null;
    const draft = computed<T>(() => is_pending.value ? typed.value as T : parameters.model());

    /** Hands the pending value over. */
    function flush(): void {
        if (timer !== null) clearTimeout(timer);
        timer = null;
        if (!is_pending.value) return;
        const value = typed.value as T;
        is_pending.value = false;
        parameters.on_commit(value);
    }

    /** Remembers a change and schedules its commit. */
    function set(value: T): void {
        typed.value = value;
        is_pending.value = true;
        if (timer !== null) clearTimeout(timer);
        const delay = COMMIT_DELAY_MS[parameters.kind];
        if (delay === 0) flush();
        else timer = setTimeout(flush, delay);
    }

    onBeforeUnmount(flush);
    return { draft, is_pending, set, flush };
}
