// External
import type { InjectionKey, Ref } from 'vue';

/** True while the builder's inputs must be disabled; provided by the configuration shell, read by form fields. */
export const builder_read_only_key: InjectionKey<Readonly<Ref<boolean>>> = Symbol('builder_read_only');
