#include "v2_host_timer_driver.h"
#include "v2_network_report.h"
#include "v2_bench_stream.h"
#include "FreeRTOS.h"
#include "task.h"

extern "C" double sim_v2_timer_now_us();
extern "C" void sim_v2_timer_advance_to(double);

namespace {
TaskHandle_t timer_task = nullptr;

void run_timer(void *)
{
    TickType_t previous = xTaskGetTickCount();
    for (;;) {
        vTaskDelay(1);
        const TickType_t now = xTaskGetTickCount();
        const TickType_t elapsed = now - previous;
        previous = now;
        if (!elapsed) continue;
        // Prevent other FreeRTOS tasks from changing the simulator scheduler
        // while it dispatches a batch of synthetic timer callbacks.
        vTaskSuspendAll();
        const double current = sim_v2_timer_now_us();
        double target = current + static_cast<double>(elapsed) * 1000000.0 / configTICK_RATE_HZ;
        // Bench pacing: simulated time never passes the granted limit (and never jumps ahead afterwards).
        const double limit = v2_bench_pace_limit_us();
        if (target > limit) target = limit > current ? limit : current;
        if (v2_bench_ring_high()) target = current;   // self-throttle instead of dropping (AB-13b)
        sim_v2_timer_advance_to(target);
        xTaskResumeAll();
        v2_network_report_poll();
        v2_bench_poll();
    }
}
}

bool v2_host_start_timer_driver()
{
    if (timer_task) return false;
    return xTaskCreate(run_timer, "SyntheticTimer", 4096, nullptr,
                       tskIDLE_PRIORITY, &timer_task) == pdPASS;
}
