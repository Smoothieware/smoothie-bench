#pragma once

#include "FreeRTOS.h"
#include "FreeRTOS_IP.h"
#include "network_status.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Configure once before starting the firmware scheduler. The descriptor remains
 * owned by the caller, must be nonblocking, and must stay open until shutdown. */
int v2_network_configure(int descriptor);

/* Prepare one firmware process before scheduler startup. The owner supplies
 * observed link state and retains the descriptor; this does not verify TAP
 * ownership or carrier. Failures leave no new descriptor or MAC configured.
 * Calls and the underlying identity/adapter lifecycle must be serialized. */
int v2_network_prepare(int descriptor, const uint8_t *mac, BaseType_t link_up);

/* Record the owner's observed link before startup or from a running task.
 * Runtime down transitions invalidate lease status immediately and notify the
 * IP task, which owns retry/DHCP recovery. The worker drains/drops down-link
 * input and queued output. Same-state updates are idempotent. This function
 * does not observe kernel carrier; a configured descriptor is not a live link. */
int v2_network_set_link(BaseType_t up);

/* Register read-only carrier observation while configured and worker stopped.
 * The callback/context must survive until worker stop. Called at most once per
 * 100 ms from the worker; must return promptly, zero with a valid link boolean,
 * or errno. Errors invalidate carrier and fail the worker. NULL/NULL removes
 * observation. Shutdown clears registration. No kernel mutation is performed. */
int v2_network_observe_link(int (*observe)(void *, BaseType_t *), void *context);

/* Conservative snapshot: true only while the stack is up and its DHCP state
 * is leased. During renewal it may temporarily report false. This reports
 * stack state, not independent proof that a router issued the lease. */
BaseType_t v2_network_has_dhcp_lease(void);

/* One coherent read of the stack's link, worker, address and DHCP state for
 * per-board observation. Task context only; reports stack facts, not router or
 * service verification. Returns EINVAL for a null argument. */
int v2_network_observe_stack(NetworkStackObservation *observation);

/* Start once after configuration; stop from a different running task before
 * shutdown. Lifecycle calls must be serialized by their owner. Stop returns
 * EIO if the worker encountered an I/O error, or ETIMEDOUT if still active;
 * in the latter case retry stop and do not shut down the adapter. */
int v2_network_start_worker(void);
int v2_network_stop_worker(void);
/* Stop the worker, mark the link down and prevent stack retries from restarting
 * it. Call from a running task other than the worker. Returns EIO on worker
 * failure or ETIMEDOUT if stopping is still pending; retry after a timeout.
 * A subsequent shutdown and configure explicitly starts a new lifecycle. */
int v2_network_disable(void);
/* May be called by a supervising task: 0 active, EIO failed, ENOENT stopped. */
int v2_network_worker_status(void);

/* One nonblocking receive attempt: 1 queued, 0 no frame, 2 backpressure and
 * retry required, 3 malformed or down-link frame dropped, -1 I/O failure.
 * Only one task may call this function. The
 * caller must surface failures; do not call while the worker is active. */
int v2_network_receive(void);

/* Cumulative malformed, oversized or down-link incoming frame drops. */
uint64_t v2_network_receive_drops(void);

/* Flush buffered transmissions: 0 empty, 2 retry when writable, -1 error.
 * Call from a FreeRTOS task, not an interrupt. */
int v2_network_flush(void);

/* Cumulative transmit rejections and queued frames discarded while down. */
uint64_t v2_network_transmit_failures(void);

/* Call after all external receive and transmit callers have stopped. Returns
 * EBUSY without changing state while the worker exists. Otherwise releases
 * retained frames, including unsent transmissions, but never closes the fd. */
int v2_network_shutdown(void);

/* Calls are task-context only. Accepted queued frames need periodic flush.
 * The stack's release flag transfers ownership even if transmission fails. */
BaseType_t v2_network_transmit(NetworkBufferDescriptor_t *buffer, BaseType_t release);

#ifdef __cplusplus
}
#endif
