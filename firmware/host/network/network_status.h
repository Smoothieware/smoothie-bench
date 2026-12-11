#pragma once

#include <stdbool.h>
#include <stdint.h>

/* Actual firmware observations, not router lease or service verification.
 * IPv4 integers use the conventional most-significant-octet-first value.
 * This C-compatible domain snapshot is never copied directly onto the wire.
 */
typedef struct NetworkStatus {
    bool carrier;
    bool stack_up;
    bool dhcp_leased;
    uint8_t mac[6];
    uint32_t ipv4_address;
    uint32_t ipv4_netmask;
    uint32_t ipv4_gateway;
    int32_t worker_errno;
    /* Linux CLOCK_MONOTONIC, sampled before the coherent stack read. */
    uint64_t capture_monotonic_ns;
    /* Positive, increasing within one board generation. */
    uint64_t sequence;
} NetworkStatus;

/* Raw actual-stack facts gathered in one critical section. Addresses already
 * use the conventional most-significant-octet-first value. Not yet validated:
 * make_network_status() normalizes it into a protocol-valid NetworkStatus.
 */
typedef struct NetworkStackObservation {
    bool owner_link_up;
    bool worker_present;
    bool worker_failed;
    bool stack_up;
    bool dhcp_leased;
    uint32_t ipv4_address;
    uint32_t ipv4_netmask;
    uint32_t ipv4_gateway;
} NetworkStackObservation;
