// Test-only fixture: start from command_handler() after module configuration.
// This hard-coded hotend is not the configurable production feedback adapter.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"
#include "Module.h"
#include "TemperatureControl.h"
#include "v2_thermal_runtime.h"
#include <cstdio>
#include <cstdlib>

using namespace smoothie::server;
static void test(void *) {
    Module *module = Module::lookup("temperature control", "hotend");
    TemperatureControl::pad_temperature_t before{}, after{};
    if (!module) { printf("THERMAL TEST FAILED: no module\n"); vTaskDelete(nullptr); }
#ifdef HOST_THERMAL_CONFIGURED
    if (!v2_thermal_healthy()) { printf("THERMAL TEST FAILED: configured feedback unavailable\n"); vTaskDelete(nullptr); }
#else
    ThermalBinding hotend{"PD0", "ADC1_0", true, {25, 10, 100}, {100000, 25, 4066, 0, 4700}, 25};
    ThermalBinding missing = hotend;
    missing.sensor_channel = "ADC1_6";
    if (v2_thermal_start({missing}) || v2_thermal_start({hotend, hotend}) || !v2_thermal_start({hotend})) {
        printf("THERMAL TEST FAILED: model setup\n");
        vTaskDelete(nullptr);
    }
#endif
    // The firmware initializes its cached reading to zero. Wait for its
    // periodic sensor callback before measuring the baseline.
    vTaskDelay(pdMS_TO_TICKS(500));
    module->request("get_current_temperature", &before);
    if (before.current_temperature < 23 || before.current_temperature > 27) {
        printf("THERMAL TEST FAILED: invalid baseline=%f\n", before.current_temperature);
        vTaskDelete(nullptr);
    }
    static OutputStream output([](const char *text, size_t length) -> size_t { return fwrite(text, 1, length, stdout); });
    if (!send_message_queue("M104 S80", &output)) { printf("THERMAL TEST FAILED: queue\n"); vTaskDelete(nullptr); }
    // The command can wait behind motion in the firmware queue. Measure the
    // heating interval only after the firmware has actually applied the target.
    const TickType_t queued_at = xTaskGetTickCount();
    do {
        vTaskDelay(pdMS_TO_TICKS(20));
        module->request("get_current_temperature", &after);
    } while (after.target_temperature != 80 && xTaskGetTickCount() - queued_at < pdMS_TO_TICKS(10000));
    if (after.target_temperature != 80) {
        printf("THERMAL TEST FAILED: target was not applied\n");
        vTaskDelete(nullptr);
    }
    printf("THERMAL TEST: target applied after %lu ticks\n", static_cast<unsigned long>(xTaskGetTickCount() - queued_at));
    vTaskDelay(pdMS_TO_TICKS(4000));
    module->request("get_current_temperature", &after);
    if (v2_thermal_healthy() && after.current_temperature > before.current_temperature + 2 && after.target_temperature == 80)
        printf("THERMAL TEST PASSED: firmware observed synthetic heating\n");
    else {
        auto state = v2_thermal_observe("ADC1_0");
        if (state) printf("THERMAL TEST FAILED: before=%f after=%f target=%f pwm=%d good=%d model=%f level=%d transitions=%lu\n", before.current_temperature, after.current_temperature, after.target_temperature, after.pwm, v2_thermal_healthy(), state->temperature_c, state->output_level, state->transitions);
        else printf("THERMAL TEST FAILED: missing observation\n");
    }
    vTaskDelete(nullptr);
}
void host_thermal_test_start() { xTaskCreate(test, "thermal-test", 4096, nullptr, 1, nullptr); }
