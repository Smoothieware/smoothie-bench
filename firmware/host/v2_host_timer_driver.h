#pragma once

// Start once from a running FreeRTOS task. This drives synthetic time; it does
// not claim physical interrupt latency or electrical timing fidelity.
bool v2_host_start_timer_driver();
