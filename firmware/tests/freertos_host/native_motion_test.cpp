// Test-only hook: call host_motion_test_start() once from command_handler()
// after its command queue is initialized. Never link this into a product build.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"
#include <Pin.h>
#include <atomic>
#include <cstdio>

static std::atomic<unsigned> rises{0}, falls{0};
static void test(void *) {
    Pin::add_observer([](int pin, bool value) { if (pin == 0) { if (value) ++rises; else ++falls; } });
    static OutputStream output([](const char *text, size_t length) -> size_t { return fwrite(text, 1, length, stdout); });
    if (!send_message_queue("G1 X1 F600", &output)) { printf("MOTION TEST FAILED: queue\n"); vTaskDelete(nullptr); }
    vTaskDelay(pdMS_TO_TICKS(4000));
    unsigned r = rises.load(), f = falls.load();
    if (r == 80 && f == 80) printf("MOTION TEST PASSED: 80 step and unstep edges\n");
    else printf("MOTION TEST FAILED: rising=%u falling=%u\n", r, f);
    vTaskDelete(nullptr);
}
void host_motion_test_start() { xTaskCreate(test, "motion-test", 4096, nullptr, 1, nullptr); }
