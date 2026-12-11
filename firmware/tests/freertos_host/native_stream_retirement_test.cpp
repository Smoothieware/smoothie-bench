// Test-only fixture for staged firmware output-stream ownership.
#include "FreeRTOS.h"
#include "task.h"
#include "semphr.h"
#include "OutputStream.h"
#include <atomic>
#include <cstdio>

static std::atomic<unsigned> destroyed{0};
static std::atomic<unsigned> writes{0};

class ObservedStream : public OutputStream {
public:
    ObservedStream() : OutputStream([](const char *, size_t size) -> size_t {
        ++writes;
        return size;
    }) {}
    ~ObservedStream() override { ++destroyed; }
};

static SemaphoreHandle_t work_finished;
static void release_work_task(void *arg)
{
    static_cast<ObservedStream *>(arg)->release_work();
    xSemaphoreGive(work_finished);
    vTaskDelete(nullptr);
}

static void test(void *)
{
    auto *idle = new ObservedStream;
    idle->retire();
    bool ok = destroyed.load() == 1;
    auto *busy = new ObservedStream;
    busy->retain_work();
    busy->retain_work();
    busy->retire();
    ok = ok && destroyed.load() == 1;
    busy->write("x", 1);
    busy->release_work();
    ok = ok && destroyed.load() == 1;
    busy->release_work();
    ok = ok && destroyed.load() == 2 && writes.load() == 0;
    work_finished = xSemaphoreCreateBinary();
    if (work_finished == nullptr) ok = false;
    unsigned completed = 0;
    for (unsigned i = 0; ok && i < 50; ++i) {
        auto *concurrent = new ObservedStream;
        concurrent->retain_work();
        if (xTaskCreate(release_work_task, "release-work", 512, concurrent, 1, nullptr) != pdPASS) {
            concurrent->release_work();
            concurrent->retire();
            ok = false;
            break;
        }
        concurrent->retire();
        xSemaphoreTake(work_finished, portMAX_DELAY);
        ok = destroyed.load() == 3 + i;
        completed = i + 1;
        vTaskDelay(pdMS_TO_TICKS(1));
    }
    if (work_finished != nullptr) vSemaphoreDelete(work_finished);
    if (!ok) printf("STREAM RETIREMENT DIAGNOSTIC: iterations=%u destroyed=%u writes=%u\n", completed, destroyed.load(), writes.load());
    printf(ok ? "STREAM RETIREMENT TEST PASSED: owners and queued work released safely\n" :
                "STREAM RETIREMENT TEST FAILED: lifetime or callback mismatch\n");
    vTaskDelete(nullptr);
}

void host_stream_retirement_test_start()
{
    xTaskCreate(test, "stream-retirement-test", 4096, nullptr, 1, nullptr);
}
