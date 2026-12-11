#include "FreeRTOS.h"
#include "task.h"
#include "queue.h"
#include <atomic>
#include <cstdlib>
#include <cstdio>
#include "v2_host_timer_driver.h"

extern "C" void v2_network_report_poll(void) {}
extern "C" double sim_v2_timer_now_us();
extern "C" void *pvPortMalloc(size_t n) { return std::malloc(n); }
extern "C" void vPortFree(void *p) { std::free(p); }
extern "C" int steptimer_setup(uint32_t, uint32_t, void *, void *);
extern "C" void unsteptimer_start();
static std::atomic<int> steps{0};
static std::atomic<int> unsteps{0};
static std::atomic<int> received{0};
static QueueHandle_t notifications;
static void step() {
    ++steps;
    unsteptimer_start();
    int value = 1;
    BaseType_t woken = pdFALSE;
    xQueueSendFromISR(notifications, &value, &woken);
    portYIELD_FROM_ISR(woken);
}
static void unstep() { ++unsteps; }

static void observe(void *)
{
    int value;
    while (xQueueReceive(notifications, &value, portMAX_DELAY) == pdPASS) ++received;
}

static void check_timer(void *)
{
    if (!v2_host_start_timer_driver() || v2_host_start_timer_driver()) std::_Exit(5);
    const double before = sim_v2_timer_now_us();
    vTaskDelay(pdMS_TO_TICKS(20));
    const double after = sim_v2_timer_now_us();
    if (after <= before || steps < 5 || unsteps < 5 || unsteps > steps || received < 5) {
        std::fprintf(stderr, "simulated timer did not advance during real FreeRTOS delay\n");
        std::_Exit(1);
    }
    std::_Exit(0);
}

int main()
{
    notifications = xQueueCreate(32, sizeof(int));
    if (!notifications || xTaskCreate(observe, "observer", 16384, nullptr, 3, nullptr) != pdPASS) return 6;
    if (!steptimer_setup(1000, 10, reinterpret_cast<void *>(step), reinterpret_cast<void *>(unstep))) return 4;
    if (xTaskCreate(check_timer, "timer-check", 16384, nullptr, 2, nullptr) != pdPASS) return 2;
    vTaskStartScheduler();
    return 3;
}
