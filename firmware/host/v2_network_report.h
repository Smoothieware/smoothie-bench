#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
/* Optional per-board observation channel. The descriptor is borrowed from the
 * supervisor grant. Validate before any startup side effect: it must be a
 * nonblocking connected Unix sequenced-packet socket. Returns 0 or errno. */
int v2_network_report_validate(int descriptor);
/* Remember the validated descriptor and this board's MAC (six bytes). Call once
 * during startup; EALREADY on repeat, EINVAL for a null MAC. */
int v2_network_report_configure(int descriptor, const uint8_t *mac);
/* Rate-limited reporting step, called by the existing synthetic timer task
 * outside its suspended-scheduler section. Sends at most four observations per
 * second; a no-op when nothing is configured. Reporting problems never stop,
 * block or alter firmware networking. */
void v2_network_report_poll(void);
#ifdef __cplusplus
}
#endif
