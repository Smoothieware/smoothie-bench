#pragma once

#ifdef __cplusplus
extern "C" {
#endif
/* Internal supervisor-to-child contract: executable, network descriptor,
 * MAC, link state ("up" or "down"), SD directory descriptor and an optional
 * network observation descriptor (see v2_network_report.h). Descriptors
 * are borrowed; the supervisor establishes ownership. The child reobserves
 * read-only kernel carrier flags at startup and through its I/O worker; the
 * launch link argument is a validated snapshot, not a continuing guarantee. */
int v2_host_startup_prepare(int argc, char *argv[]);
int v2_host_sd_root(void);
/* Trailing "--bench-*" options, validated by the bench stream module. */
int v2_host_extra_option_count(void);
const char *v2_host_extra_option(int index);
#ifdef __cplusplus
}
#endif
