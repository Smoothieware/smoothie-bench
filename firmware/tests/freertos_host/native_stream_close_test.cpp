// Test-only fixture for the real staged firmware OutputStream and kernel.
#include "FreeRTOS.h"
#include "task.h"
#include "semphr.h"
#include "OutputStream.h"
#include <atomic>
#include <cstdio>

static SemaphoreHandle_t entered, release_writer;
static std::atomic<bool> close_returned{false};
static std::atomic<bool> writer_entered{false};
static std::atomic<unsigned> calls{0};
static OutputStream *stream;

static void writer(void *)
{
    stream->write("x", 1);
    vTaskDelete(nullptr);
}

static void closer(void *)
{
    xSemaphoreTake(entered, portMAX_DELAY);
    stream->set_closed();
    close_returned.store(true);
    vTaskDelete(nullptr);
}

static void test(void *)
{
    entered = xSemaphoreCreateBinary();
    release_writer = xSemaphoreCreateBinary();
    static OutputStream output([](const char *, size_t n) -> size_t {
        ++calls;
        writer_entered.store(true);
        xSemaphoreGive(entered);
        xSemaphoreTake(release_writer, portMAX_DELAY);
        return n;
    });
    stream = &output;
    xTaskCreate(closer, "close-test-close", 4096, nullptr, 1, nullptr);
    xTaskCreate(writer, "close-test-write", 4096, nullptr, 1, nullptr);
    for (unsigned i = 0; i < 100 && !writer_entered.load(); ++i)
        vTaskDelay(pdMS_TO_TICKS(10));
    vTaskDelay(pdMS_TO_TICKS(200));
    const bool early = close_returned.load();
    xSemaphoreGive(release_writer);
    for (unsigned i = 0; i < 100 && !close_returned.load(); ++i)
        vTaskDelay(pdMS_TO_TICKS(10));
    const bool closed = close_returned.load();
    if (closed) output.write("y", 1);
    if (!writer_entered.load() || early || !closed || calls.load() != 1)
        printf("STREAM CLOSE TEST FAILED: close raced an active or subsequent write\n");
    else
        printf("STREAM CLOSE TEST PASSED: close waits for active write\n");
    vTaskDelete(nullptr);
}

void host_stream_close_test_start()
{
    xTaskCreate(test, "stream-close-test", 4096, nullptr, 1, nullptr);
}
