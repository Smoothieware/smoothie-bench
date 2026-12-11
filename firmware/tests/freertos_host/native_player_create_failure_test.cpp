// Test-only firmware hook. Link with --wrap=xTaskCreate and call
// host_player_create_failure_test_start() after the command queue is created.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"

#include <atomic>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>

static std::atomic<bool> fail_player_creation{true};
extern "C" BaseType_t __real_xTaskCreate(TaskFunction_t, const char *, configSTACK_DEPTH_TYPE,
                                         void *, UBaseType_t, TaskHandle_t *);
extern "C" BaseType_t __wrap_xTaskCreate(TaskFunction_t task, const char *name,
                                         configSTACK_DEPTH_TYPE depth, void *argument,
                                         UBaseType_t priority, TaskHandle_t *handle)
{
    if (name && std::strcmp(name, "PlayThread") == 0 && fail_player_creation.exchange(false))
        return errCOULD_NOT_ALLOCATE_REQUIRED_MEMORY;
    return __real_xTaskCreate(task, name, depth, argument, priority, handle);
}

static std::mutex output_mutex;
static std::string output_text;
static bool send_and_wait(OutputStream& output, const char *command)
{
    if (!send_message_queue(command, &output)) return false;
    for (unsigned i = 0; i < 500 && !output.is_done(); ++i)
        vTaskDelay(pdMS_TO_TICKS(10));
    return output.is_done();
}

static void test(void *)
{
    static OutputStream output([](const char *text, size_t length) -> size_t {
        std::lock_guard<std::mutex> lock(output_mutex);
        output_text.append(text, length);
        return length;
    });
    output.set_done();
    bool first = send_and_wait(output, "m23 test.gcode");
    std::string initial;
    {
        std::lock_guard<std::mutex> lock(output_mutex);
        initial.swap(output_text);
    }
    bool second = send_and_wait(output, "m23 test.gcode");
    std::string retry;
    {
        std::lock_guard<std::mutex> lock(output_mutex);
        retry = output_text;
    }
    if (first && second && initial.find("file.open failed") != std::string::npos &&
        retry.find("File selected") != std::string::npos &&
        retry.find("Currently printing") == std::string::npos)
        std::printf("PLAYER TASK FAILURE TEST PASSED: failed creation leaves player reusable\n");
    else
        std::printf("PLAYER TASK FAILURE TEST FAILED: first=%d second=%d first_output=%s retry_output=%s\n",
                    first, second, initial.c_str(), retry.c_str());
    vTaskDelete(nullptr);
}

void host_player_create_failure_test_start()
{
    xTaskCreate(test, "player-create-failure-test", 4096, nullptr, 1, nullptr);
}
