// External
import type { InjectionKey, Ref } from 'vue';

/** What an app's content knows about the window it is in. Outside a desktop window there is none. */
export interface DesktopSurface {
    /** The window has the keyboard and can be seen. Only then may a control be held down. */
    is_active: Readonly<Ref<boolean>>;
    /** The window is minimised or fully covered: drawings and pictures can rest. */
    is_hidden: Readonly<Ref<boolean>>;
    /** Goes up whenever the title bar is pressed, which ends a held control. */
    title_presses: Readonly<Ref<number>>;
}

/** Provided by each desktop window to the app inside it. */
export const desktop_surface: InjectionKey<DesktopSurface> = Symbol('desktop_surface');
