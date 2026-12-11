// Test-only hook installed after the firmware command queue is created.
#include "FreeRTOS.h"
#include "task.h"
#include "MessageQueue.h"
#include "OutputStream.h"
#include <cstdio>

void host_subroutine_lifetime_test_check(OutputStream *output)
{
    if (output->is_done())
        printf("SUBROUTINE LIFETIME TEST PASSED: completed command releases stream\n");
    else
        printf("SUBROUTINE LIFETIME TEST FAILED: completed command retains stream\n");
}

static void test(void *)
{
    static OutputStream output;
    output.set_subroutine_def("test");
    if (!send_message_queue("o test", &output, false))
        printf("SUBROUTINE LIFETIME TEST FAILED: queue submission\n");
    vTaskDelete(nullptr);
}

void host_subroutine_lifetime_test_start()
{
    xTaskCreate(test, "subroutine-lifetime-test", 4096, nullptr, 1, nullptr);
}
