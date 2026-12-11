// Test-only hook installed after the firmware command queue is created.
#include "FreeRTOS.h"
#include "task.h"
#include "Consoles.h"
#include "OutputStream.h"
#include <atomic>
#include <cstdio>

static std::atomic<unsigned> first_writes{0}, second_writes{0};

static void test(void *)
{
    static OutputStream first([](const char *, size_t size) -> size_t { ++first_writes; return size; });
    static OutputStream second([](const char *, size_t size) -> size_t { ++second_writes; return size; });
    first.set_done();
    second.set_done();
    char line1[132]{}, line2[132]{};
    size_t count1 = 0, count2 = 0;
    bool discard1 = false, discard2 = false;
    char query[] = "?";
    // Neither queued query can be consumed before the ownership checks.
    vTaskSuspendAll();
    const bool ok1 = process_command_buffer(1, query, &first, line1, count1, discard1, false);
    const bool ok2 = process_command_buffer(1, query, &second, line2, count2, discard2, false);
    const bool retained = !first.is_done() && !second.is_done();
    xTaskResumeAll();
    if (!ok1 || !ok2 || !retained) {
        printf("QUERY LIFETIME TEST FAILED: queued queries did not retain both streams\n");
        vTaskDelete(nullptr);
    }
    for (unsigned i = 0; i < 500 && (!first.is_done() || !second.is_done()); ++i)
        vTaskDelay(pdMS_TO_TICKS(10));
    if (!first.is_done() || !second.is_done() || !first_writes.load() || !second_writes.load())
        printf("QUERY LIFETIME TEST FAILED: queries did not release both streams after output\n");
    else
        printf("QUERY LIFETIME TEST PASSED: queued queries retain both streams\n");
    vTaskDelete(nullptr);
}

void host_query_lifetime_test_start()
{
    xTaskCreate(test, "query-lifetime-test", 4096, nullptr, 1, nullptr);
}
