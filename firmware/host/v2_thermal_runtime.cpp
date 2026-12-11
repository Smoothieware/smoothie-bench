#include "v2_thermal_runtime.h"
#include "FreeRTOS.h"
#include "task.h"
#include <memory>
#include "Dispatcher.h"
#include "OutputStream.h"
#include "Module.h"
#include <cstdio>

extern "C" double sim_v2_timer_now_us();
namespace smoothie::server {
namespace {
// Process lifetime: avoid destruction after the HAL's static registries.
v2::ThermalRuntime* runtime = nullptr;
std::vector<v2::ThermalBinding> started_bindings;
struct SchedulerHold {
    SchedulerHold() { vTaskSuspendAll(); }
    ~SchedulerHold() { xTaskResumeAll(); }
};
bool fault_reported = false;
void report_health_failure()
{
    if (runtime->healthy() || fault_reported) return;
    fault_reported = true;
    std::printf("ERROR: synthetic thermal feedback became unhealthy; halting firmware\n");
    Module::broadcast_halt(true);
}
double now_seconds() { return sim_v2_timer_now_us() / 1000000.0; }
void run_feedback(void*)
{
    const TickType_t period = pdMS_TO_TICKS(10) ? pdMS_TO_TICKS(10) : 1;
    for (;;) {
        vTaskDelay(period);
        SchedulerHold hold;
        runtime->advance(now_seconds());
        report_health_failure();
    }
}
}
bool v2_thermal_start(const std::vector<ThermalBinding>& bindings)
{
    SchedulerHold hold;
    if (runtime) return false;
    auto candidate = std::make_unique<v2::ThermalRuntime>();
    if (!candidate->start(bindings, now_seconds)) return false;
    runtime = candidate.get();
    started_bindings = bindings;
    if (xTaskCreate(run_feedback, "ThermalFeedback", 4096, nullptr, tskIDLE_PRIORITY, nullptr) != pdPASS) {
        runtime = nullptr;
        return false;
    }
    candidate.release();
    Dispatcher::getInstance()->add_handler("sim-thermal", [](std::string& arguments, OutputStream& output) {
        SchedulerHold hold;
        const auto response = runtime->command(arguments);
        report_health_failure();
        output.printf("%s",response.c_str());
        return true;
    });
    return true;
}
const std::vector<ThermalBinding>& v2_thermal_bindings() { return started_bindings; }
bool v2_thermal_healthy()
{
    SchedulerHold hold;
    return runtime && runtime->healthy();
}
std::optional<ThermalObservation> v2_thermal_observe(const std::string& sensor_channel)
{
    SchedulerHold hold;
    return runtime ? runtime->observe(sensor_channel) : std::nullopt;
}
}
