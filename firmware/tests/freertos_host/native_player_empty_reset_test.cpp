// Hold the first real firmware player task to expose overlapping reset ownership.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"
#include <atomic>
#include <cstdio>
#include <cstring>
#include <string>

static std::atomic<bool> release_first{false};
static std::atomic<unsigned> starts{0};
static TaskFunction_t first_entry;
static void *first_argument;
static std::string response;
extern "C" BaseType_t __real_xTaskCreate(TaskFunction_t, const char *, configSTACK_DEPTH_TYPE,
                                         void *, UBaseType_t, TaskHandle_t *);
static void held_player(void *)
{
    while (!release_first.load()) vTaskDelay(pdMS_TO_TICKS(10));
    first_entry(first_argument);
}
extern "C" BaseType_t __wrap_xTaskCreate(TaskFunction_t task, const char *name,
                                         configSTACK_DEPTH_TYPE depth, void *argument,
                                         UBaseType_t priority, TaskHandle_t *handle)
{
    if (name && std::strcmp(name, "PlayThread") == 0) {
        if (starts.fetch_add(1) == 0) {
            first_entry = task;
            first_argument = argument;
            return __real_xTaskCreate(held_player, name, depth, nullptr, priority, handle);
        }
    }
    return __real_xTaskCreate(task, name, depth, argument, priority, handle);
}
static bool send_and_wait(OutputStream& output, const char *command)
{
    if (!send_message_queue(command, &output)) return false;
    for (unsigned i = 0; i < 500 && !output.is_done(); ++i) vTaskDelay(pdMS_TO_TICKS(10));
    return output.is_done();
}
static void test(void *)
{
    static OutputStream output([](const char *data, size_t length) { response.append(data, length); return length; });
    output.set_done();
    bool selected = send_and_wait(output, "m23 empty.gcode");
    bool reset = send_and_wait(output, "M26");
    vTaskDelay(pdMS_TO_TICKS(500));
    unsigned before_release = starts.load();
    if (!selected || !reset || before_release != 1) {
        std::printf("PLAYER EMPTY RESET TEST FAILED: selected=%d reset=%d tasks_before_release=%u\n", selected, reset, before_release);
        vTaskDelete(nullptr);
        return;
    }
    release_first.store(true);
    for (unsigned i = 0; i < 500 && starts.load() < 2; ++i) vTaskDelay(pdMS_TO_TICKS(10));
    std::printf("PLAYER RESET TEST: replacement task observed, tasks=%u\n", starts.load());
    vTaskDelay(pdMS_TO_TICKS(1000));
    bool next_selected = send_and_wait(output, "m23 test.gcode");
    bool next_started = send_and_wait(output, "M24");
    vTaskDelay(pdMS_TO_TICKS(1000));
    std::printf("PLAYER EMPTY RESET TEST: selected=%d started=%d\n", next_selected, next_started);
    response.clear();
    bool position_reported = send_and_wait(output, "M114");
    std::printf("PLAYER RESET TEST: position request completed=%d\n", position_reported);
    if (starts.load() == 3 && next_selected && next_started && position_reported && response.find("X:1.0000") != std::string::npos)
        std::printf("PLAYER EMPTY RESET TEST PASSED: a later file executes after empty reset\n");
    else
        std::printf("PLAYER EMPTY RESET TEST FAILED: tasks=%u position=%s\n", starts.load(), response.c_str());
    vTaskDelete(nullptr);
}
void host_player_reset_test_start()
{
    xTaskCreate(test, "player-reset-test", 4096, nullptr, 1, nullptr);
}
