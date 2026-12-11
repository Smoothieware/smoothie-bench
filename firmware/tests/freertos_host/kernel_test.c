#include "FreeRTOS.h"
#include "task.h"
#include "queue.h"
#include "semphr.h"
#include "timers.h"
#include <stdlib.h>
void *pvPortMalloc(size_t n) { return malloc(n); }
void vPortFree(void *p) { free(p); }
static QueueHandle_t queue;
static SemaphoreHandle_t mutex;
static void timer_callback(TimerHandle_t timer) { (void)timer; int value = 99; if (xQueueSend(queue, &value, 0) != pdPASS) abort(); }
static void producer(void *unused) {
    (void)unused;
    if (xSemaphoreTake(mutex, 100) != pdPASS) abort();
    int value = 42;
    if (xQueueSend(queue, &value, 0) != pdPASS) abort();
    if (xSemaphoreGive(mutex) != pdPASS) abort();
    vTaskDelete(NULL);
}
static void consumer(void *unused) {
    (void)unused;
    int value = 0;
    if (xSemaphoreTake(mutex, 0) != pdPASS) abort();
    vTaskDelay(5);
    if (xQueueReceive(queue, &value, 0) != errQUEUE_EMPTY) abort();
    if (xSemaphoreGive(mutex) != pdPASS) abort();
    if (xQueueReceive(queue, &value, 100) != pdPASS || value != 42) abort();
    if (xQueueReceive(queue, &value, 500) != pdPASS || value != 99) abort();
    if (xQueueReceive(queue, &value, 10) != errQUEUE_EMPTY) abort();
    vTaskEndScheduler();
    abort();
}
int main(void) {
    queue = xQueueCreate(2, sizeof(int));
    mutex = xSemaphoreCreateMutex();
    TimerHandle_t timer = xTimerCreate("test", 50, pdFALSE, NULL, timer_callback);
    if (!queue || !mutex || !timer || xTimerStart(timer, 0) != pdPASS) return 1;
    if (xTaskCreate(producer, "producer", 16384, NULL, 1, NULL) != pdPASS) return 2;
    if (xTaskCreate(consumer, "consumer", 16384, NULL, 2, NULL) != pdPASS) return 3;
    vTaskStartScheduler();
    return 0;
}
