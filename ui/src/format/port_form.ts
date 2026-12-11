// External
import type { PortMap } from '@shared-types/generated';

/** Whether a bind address is reachable only from this computer. */
export function is_loopback(bind: string): boolean {
    return bind === '::1' || bind === 'localhost' || /^127(\.\d{1,3}){3}$/.test(bind.trim());
}

/** A copy of the map with one redirect's host port changed. */
export function with_host_port(ports: PortMap, name: string, host_port: number): PortMap {
    return { ...ports, redirects: ports.redirects.map(item => item.name === name ? { ...item, host_port } : item) };
}
