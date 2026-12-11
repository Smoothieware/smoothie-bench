// Test-only hook: hold the real player entry until its initiating stream retires.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"

#include <atomic>
#include <cstdio>
#include <cstring>

static std::atomic<bool> release_player{false};
static std::atomic<bool> destroyed{false};
static TaskFunction_t player_entry;
static void *player_argument;

extern "C" BaseType_t __real_xTaskCreate(TaskFunction_t, const char *, configSTACK_DEPTH_TYPE,
                                         void *, UBaseType_t, TaskHandle_t *);
static void held_player(void *)
{
    while (!release_player.load()) vTaskDelay(pdMS_TO_TICKS(10));
    player_entry(player_argument);
}
extern "C" BaseType_t __wrap_xTaskCreate(TaskFunction_t task, const char *name,
                                         configSTACK_DEPTH_TYPE depth, void *argument,
                                         UBaseType_t priority, TaskHandle_t *handle)
{
    if (name && std::strcmp(name, "PlayThread") == 0) {
        player_entry = task;
        player_argument = argument;
        return __real_xTaskCreate(held_player, name, depth, nullptr, priority, handle);
    }
    return __real_xTaskCreate(task, name, depth, argument, priority, handle);
}

class TestStream : public OutputStream {
public:
    TestStream() : OutputStream([](const char *, size_t length) { return length; }) {}
    ~TestStream() override { destroyed.store(true); }
};

static bool send_and_wait(OutputStream& output, const char *command)
{
    if (!send_message_queue(command, &output)) return false;
    for (unsigned i = 0; i < 500 && !output.is_done(); ++i) vTaskDelay(pdMS_TO_TICKS(10));
    return output.is_done();
}

static void test(void *)
{
    auto *connection = new TestStream;
    connection->set_done();
    bool selected = send_and_wait(*connection, "play /sd/test.gcode -p -v -t");
    connection->retire();
    if (!selected || destroyed.load()) {
        std::printf("PLAYER STREAM TEST FAILED: selected=%d player_created=%d destroyed=%d\n",
                    selected, player_entry != nullptr, destroyed.load());
        vTaskDelete(nullptr);
        return;
    }
    // Allow the command task's idle callback to run before resuming playback.
    vTaskDelay(pdMS_TO_TICKS(500));
    static OutputStream control([](const char *, size_t length) { return length; });
    control.set_done();
    bool started = send_and_wait(control, "M24");
    release_player.store(true);
    for (unsigned i = 0; i < 500 && !destroyed.load(); ++i) vTaskDelay(pdMS_TO_TICKS(10));
    if (started && destroyed.load())
        std::printf("PLAYER STREAM TEST PASSED: retired stream survives playback and is released\n");
    else
        std::printf("PLAYER STREAM TEST FAILED: started=%d destroyed=%d\n", started, destroyed.load());
    vTaskDelete(nullptr);
}

void host_player_stream_lifetime_test_start()
{
    xTaskCreate(test, "player-stream-lifetime-test", 4096, nullptr, 1, nullptr);
}
