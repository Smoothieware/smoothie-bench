// Test-only hook installed after the firmware command queue is created.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"
#include <atomic>
#include <cstdio>

static std::atomic<unsigned> writes{0};
static std::atomic<bool> queue_full_checked{false};

// Called by the test-only staging hook immediately before the second command.
void host_stream_lifetime_test_check(OutputStream *output)
{
    if (!queue_full_checked.load())
        printf("STREAM LIFETIME TEST FAILED: rejected queue submission retained stream\n");
    else if (writes.load() == 0)
        printf("STREAM LIFETIME TEST FAILED: first command did not run\n");
    else if (output->is_done())
        printf("STREAM LIFETIME TEST FAILED: stream released with command pending\n");
    else
        printf("STREAM LIFETIME TEST PASSED: queued command retains stream\n");
}

static void test(void *)
{
    static OutputStream output([](const char *, size_t size) -> size_t {
        ++writes;
        return size;
    });
    static OutputStream rejected;
    rejected.set_done();
    // Queue both commands before the dispatcher can consume either one.
    vTaskSuspendAll();
    const bool first = send_message_queue("M114", &output, false);
    const bool second = send_message_queue("G4 P3000", &output, false);
    bool filled = true;
    for (unsigned i = 0; i < 8; ++i)
        filled = send_message_queue("M114", &output, false) && filled;
    const bool overflow = send_message_queue("M114", &rejected, false);
    queue_full_checked.store(filled && !overflow && rejected.is_done());
    xTaskResumeAll();
    if (!first || !second) {
        printf("STREAM LIFETIME TEST FAILED: queue submission\n");
        vTaskDelete(nullptr);
    }
    vTaskDelete(nullptr);
}

void host_stream_lifetime_test_start()
{
    xTaskCreate(test, "stream-lifetime-test", 4096, nullptr, 1, nullptr);
}
