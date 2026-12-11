#include "FreeRTOS.h"
#include "task.h"
#include "queue.h"
#include "FreeRTOS_IP.h"
#include "FreeRTOS_IP_Private.h"
#include "FreeRTOS_DHCP.h"
#include "NetworkBufferManagement.h"
#include "NetworkInterface.h"
#include "v2_network_identity.h"
#include "network_status.h"
#include <stdlib.h>
#include <stdint.h>
#include <stdatomic.h>
#include <errno.h>
#include <string.h>
#include <stdio.h>
#include <fcntl.h>
#include <sys/socket.h>
#include <unistd.h>
extern void inet_addr_convert(uint32_t address, uint8_t octets[4]);
extern int v2_network_configure(int fd);
extern int v2_network_prepare(int fd, const uint8_t *mac, BaseType_t link_up);
extern int v2_host_startup_prepare(int argc, char *argv[]);
extern int v2_host_sd_root(void);
extern int test_firmware_network_start(void);
extern int v2_network_receive(void);
extern int v2_network_shutdown(void);
extern int v2_network_disable(void);
extern void xNetworkDeInitialise(void);
extern int v2_network_flush(void);
extern int v2_network_start_worker(void);
extern int v2_network_stop_worker(void);
extern int v2_network_worker_status(void);
extern int v2_network_set_link(BaseType_t up);
extern int v2_network_observe_link(int (*observe)(void *, BaseType_t *), void *context);
static _Atomic int observed_carrier = 1;
static int read_observed_carrier(void *context, BaseType_t *up) {
    if (context != &observed_carrier) return EINVAL;
    const int value = atomic_load(&observed_carrier);
    if (value < 0) return ENODEV;
    *up = value;
    return 0;
}
extern BaseType_t v2_network_has_dhcp_lease(void);
extern int v2_network_observe_stack(NetworkStackObservation *);
extern int v2_network_report_configure(int, const uint8_t *);
extern void v2_network_report_poll(void);
static int report_peer = -1;
/* Raw actual-stack facts (-1 = not asserted at this layer). The DHCP state machine can still say "leased"
   while the link or worker is down; make_network_status clears that and the wire flags prove it. */
static void expect_stack(int exit_code, int stack_up, int leased, int failed) {
    NetworkStackObservation seen;
    memset(&seen, 0, sizeof(seen));
    if (v2_network_observe_stack(&seen) != 0 || (stack_up >= 0 && seen.stack_up != (bool)stack_up) ||
        (leased >= 0 && seen.dhcp_leased != (bool)leased) || seen.worker_failed != (bool)failed ||
        (leased > 0 && !seen.ipv4_address)) _Exit(exit_code);
}
/* One real wire report through the rate-limited poll: magic, size, flags, MAC, rate limit. */
static void expect_report(int exit_code, uint8_t flags) {
    static const uint8_t mac[6] = {2, 9, 8, 7, 6, 5};
    vTaskDelay(pdMS_TO_TICKS(300));
    uint8_t packet[64];
    v2_network_report_poll();
    const ssize_t n = read(report_peer, packet, sizeof(packet));
    if (n != 48 || memcmp(packet, "SSN1", 4) != 0 || packet[4] != flags ||
        memcmp(packet + 8, mac, 6) != 0) _Exit(exit_code);
    v2_network_report_poll(); /* within 250 ms: no second report */
    if (read(report_peer, packet, sizeof(packet)) >= 0 || (errno != EAGAIN && errno != EWOULDBLOCK)) _Exit(exit_code + 1);
}
extern uint64_t v2_network_transmit_failures(void);
extern uint64_t v2_network_receive_drops(void);
extern BaseType_t v2_network_transmit(NetworkBufferDescriptor_t *buffer, BaseType_t release);
static void stage(const char *name) {
    fprintf(stderr, "{\"type\":\"progress\",\"network_test_stage\":\"%s\"}\n", name);
    fflush(stderr);
}
static int peer;
static int host_fd;
static const uint8_t expected_mac[6] = {2, 9, 8, 7, 6, 5};
extern QueueHandle_t xNetworkEventQueue;
static volatile int network_up;
static _Atomic int monitor_completed;
void vApplicationIPNetworkEventHook(eIPCallbackEvent_t event) { network_up = event == eNetworkUp; }
#if ipconfigUSE_DHCP_HOOK
eDHCPCallbackAnswer_t xApplicationDHCPHook(eDHCPCallbackPhase_t phase, uint32_t address) {
    (void)phase; (void)address;
    return eDHCPUseDefaults;
}
#endif
static int message_type(const uint8_t *p, size_t n) {
    if (n < 285 || p[12] != 8 || p[13] != 0 || p[14] != 0x45 || p[23] != 17 || p[34] != 0 || p[35] != 68 || p[36] != 0 || p[37] != 67) return 0;
    if (p[278] != 0x63 || p[279] != 0x82 || p[280] != 0x53 || p[281] != 0x63) return 0;
    unsigned sum = 0;
    for (size_t i = 14; i < 34; i += 2) sum += (p[i] << 8) | p[i + 1];
    while (sum >> 16) sum = (sum & 65535) + (sum >> 16);
    if (sum != 65535) _Exit(81);
    size_t i = 282;
    while (i < n && p[i] != 255) {
        if (p[i] == 0) { ++i; continue; }
        if (i + 1 >= n || i + 2 + p[i + 1] > n) return 0;
        if (p[i] == 53 && p[i + 1] == 1) return p[i + 2];
        i += 2 + p[i + 1];
    }
    return 0;
}
static void reply(uint8_t *packet, uint8_t type, int corrupt_checksum) {
    static const uint8_t server_mac[] = {2,0,0,0,0,2};
    static const uint8_t source_ip[] = {10,77,0,1};
    static const uint8_t offered_ip[] = {10,77,0,42};
    uint8_t options[] = {53,1,2,54,4,10,77,0,1,51,4,0,0,14,16,1,4,255,255,255,0,3,4,10,77,0,1,255};
    options[2] = type;
    const size_t size = 282 + sizeof(options);
    memset(packet, 0xff, 6); memcpy(packet + 6, server_mac, 6);
    packet[16] = (uint8_t)((size - 14) >> 8); packet[17] = (uint8_t)(size - 14);
    packet[24] = 0; packet[25] = 0;
    memcpy(packet + 26, source_ip, 4); memset(packet + 30, 255, 4);
    unsigned sum = 0; for (size_t i = 14; i < 34; i += 2) sum += (packet[i] << 8) | packet[i+1];
    while (sum >> 16) sum = (sum & 65535) + (sum >> 16);
    sum = (~sum) & 65535; packet[24] = (uint8_t)(sum >> 8); packet[25] = (uint8_t)sum;
    packet[34] = 0; packet[35] = 67; packet[36] = 0; packet[37] = 68;
    packet[38] = (uint8_t)((size - 34) >> 8); packet[39] = (uint8_t)(size - 34);
    packet[40] = 0; packet[41] = 0;
    packet[42] = 2;
    memcpy(packet + 58, offered_ip, 4); memcpy(packet + 62, source_ip, 4);
    memcpy(packet + 282, options, sizeof(options));
    unsigned udp_sum = 17 + (unsigned)(size - 34);
    for (size_t j = 26; j < 34; j += 2) udp_sum += (packet[j] << 8) | packet[j+1];
    for (size_t j = 34; j < size; j += 2) udp_sum += (packet[j] << 8) | (j + 1 < size ? packet[j+1] : 0);
    while (udp_sum >> 16) udp_sum = (udp_sum & 65535) + (udp_sum >> 16);
    udp_sum = (~udp_sum) & 65535; if (!udp_sum) udp_sum = 65535;
    packet[40] = (uint8_t)(udp_sum >> 8); packet[41] = (uint8_t)udp_sum;
    if (corrupt_checksum) packet[40] ^= 0x80;
    if (write(peer, packet, size) != (ssize_t)size) _Exit(82);
}
static QueueHandle_t lifecycle_results;
typedef struct { int operation; int result; } LifecycleResult;
static void lifecycle_racer(void *arg) {
    int operation = (int)(intptr_t)arg;
    if (operation == 1) taskYIELD();
    LifecycleResult result = {operation, operation ? v2_network_disable() : xNetworkInterfaceInitialise()};
    if (xQueueSend(lifecycle_results, &result, 1000) != pdPASS) _Exit(159);
    vTaskDelete(NULL);
}

static void monitor(void *arg) {
    stage("monitor-started");
    (void)arg;
    /* Regression: an initially-down interface must still run its observer;
       otherwise the IP task can never discover that carrier has returned. */
    vTaskDelay(20);
    if (xGetPhyLinkStatus() != pdFALSE || network_up ||
        v2_network_has_dhcp_lease() != pdFALSE || v2_network_worker_status() != 0) _Exit(178);
    uint8_t premature[1600];
    if (read(peer, premature, sizeof(premature)) >= 0 ||
        (errno != EAGAIN && errno != EWOULDBLOCK)) _Exit(179);
    atomic_store(&observed_carrier, 1);
    for (int i = 0; i < 100 && xGetPhyLinkStatus() != pdTRUE; ++i) vTaskDelay(1);
    if (xGetPhyLinkStatus() != pdTRUE) _Exit(180);
#if ipconfigUSE_DHCP_HOOK
    for (int i = 0; i < 800 && !network_up; ++i) vTaskDelay(10);
    if (!network_up || FreeRTOS_IsNetworkUp() != pdTRUE || v2_network_has_dhcp_lease() != pdFALSE) _Exit(149);
    expect_stack(192, 1, 0, 0);
    atomic_store(&monitor_completed, 1);
    vTaskEndScheduler();
    abort();
#endif
    uint8_t data[1600], discover[1600]; int state = 0;
    TickType_t corrupt_sent_at = 0;
    for (int i = 0; i < 800 && !network_up; i++) {
        ssize_t n = read(peer, data, sizeof(data));
        if (n > 0) {
            int type = message_type(data, (size_t)n);
            if (type == 1 && state == 0) {
                if (memcmp(data + 6, expected_mac, sizeof(expected_mac)) != 0) _Exit(146);
                memset(discover, 0, sizeof(discover));
                memcpy(discover, data, (size_t)n);
                reply(data, 2, 1);
                corrupt_sent_at = xTaskGetTickCount();
                state = 1;
            } else if (type == 3 && state == 1) {
                _Exit(145); // A corrupted DHCP offer must not be accepted.
            } else if (type == 3 && state == 2) {
                reply(data, 5, 0); state = 3;
            }
        }
        if (state == 1 && v2_network_has_dhcp_lease() != pdFALSE) _Exit(148);
        if (state == 1 && xTaskGetTickCount() - corrupt_sent_at >= 100) {
            reply(discover, 2, 0);
            state = 2;
        }
        if (!network_up) vTaskDelay(10);
    }
    if (!network_up || state != 3) _Exit(87 + state);
    if (v2_network_has_dhcp_lease() != pdTRUE) _Exit(147);
    stage("initial-lease-received");
    expect_stack(193, 1, 1, 0);
    {
        int pair[2];
        static const uint8_t mac[6] = {2, 9, 8, 7, 6, 5};
        if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, pair) != 0) _Exit(190);
        if (v2_network_report_configure(pair[1], mac) != 0 || v2_network_report_configure(pair[1], mac) != EALREADY) _Exit(191);
        report_peer = pair[0];
        expect_report(194, 7);
    }
    if (v2_network_stop_worker() != 0 ||
        v2_network_observe_link(read_observed_carrier, &observed_carrier) != 0 ||
        v2_network_start_worker() != 0) _Exit(176);
    /* Owner-observed carrier changes must invalidate status immediately and
       let the real IP task perform fresh DHCP after link recovery. */
    stage("observer-registered-worker-started");
    atomic_store(&observed_carrier, 0);
    for (int i = 0; i < 100 && xGetPhyLinkStatus() != pdFALSE; ++i) vTaskDelay(1);
    if (xGetPhyLinkStatus() != pdFALSE ||
        v2_network_has_dhcp_lease() != pdFALSE || v2_network_worker_status() != 0) _Exit(169);
    if (v2_network_set_link(pdFALSE) != 0 || v2_network_set_link(2) != EINVAL) _Exit(170);
    NetworkBufferDescriptor_t *link_buffer = pxGetNetworkBufferWithDescriptor(64, 0);
    if (!link_buffer) _Exit(171);
    memset(link_buffer->pucEthernetBuffer, 0x44, 60);
    link_buffer->xDataLength = 60;
    if (v2_network_transmit(link_buffer, pdTRUE) != pdFAIL) _Exit(172);
    for (int i = 0; i < 100 && network_up; ++i) vTaskDelay(1);
    if (network_up || FreeRTOS_IsNetworkUp() != pdFALSE) _Exit(173);
    stage("carrier-down-network-down");
    expect_stack(196, 0, -1, 0);
    expect_report(197, 0);
    atomic_store(&observed_carrier, 1);
    for (int i = 0; i < 100 && xGetPhyLinkStatus() != pdTRUE; ++i) vTaskDelay(1);
    if (xGetPhyLinkStatus() != pdTRUE ||
        v2_network_has_dhcp_lease() != pdFALSE) _Exit(174);
    stage("carrier-up-observed");
    int reconnected = 0;
    for (int i = 0; i < 800 && !network_up; ++i) {
        ssize_t n = read(peer, data, sizeof(data));
        if (n > 0) {
            int type = message_type(data, (size_t)n);
            if (type == 1) { reply(data, 2, 0); reconnected = 1; }
            else if (type == 3 && reconnected == 1) { reply(data, 5, 0); reconnected = 2; }
        }
        if (!network_up) vTaskDelay(10);
    }
    if (reconnected != 2 || !network_up || v2_network_has_dhcp_lease() != pdTRUE ||
        v2_network_set_link(pdTRUE) != 0) _Exit(175);
    expect_stack(199, 1, 1, 0);
    expect_report(200, 7);
    printf("{\"type\":\"progress\",\"runtime_link_down_reconnect\":true,\"lease_source\":\"synthetic-test-peer\"}\n");
    if (v2_network_stop_worker() != 0 || v2_network_observe_link(NULL, NULL) != 0 ||
        v2_network_start_worker() != 0) _Exit(177);
    stage("observer-removed-worker-restarted");
    /* Preserve the DHCP lease while forcing transport failure. The kernel
       socket remains alive through saved_transport; only the worker's fd fails. */
    int saved_transport = dup(host_fd);
    int broken_transport = open("/dev/null", O_RDWR | O_NONBLOCK | O_CLOEXEC);
    if (saved_transport < 0 || broken_transport < 0 ||
        dup2(broken_transport, host_fd) < 0) _Exit(165);
    close(broken_transport);
    for (int i = 0; i < 100 && v2_network_worker_status() != EIO; ++i) vTaskDelay(1);
    if (v2_network_worker_status() != EIO || v2_network_has_dhcp_lease() != pdFALSE) _Exit(166);
    expect_stack(202, -1, -1, 1);
    expect_report(203, 0);
    if (v2_network_stop_worker() != EIO || dup2(saved_transport, host_fd) < 0) _Exit(167);
    close(saved_transport);
    if (v2_network_start_worker() != 0 || v2_network_has_dhcp_lease() != pdTRUE) _Exit(168);
    expect_stack(205, 1, 1, 0);
    expect_report(206, 7);
    printf("{\"type\":\"progress\",\"network_observation_reports\":true,\"lease_source\":\"synthetic-test-peer\"}\n");
    if (v2_network_worker_status() != 0) _Exit(137);
    if (v2_network_shutdown() != EBUSY) _Exit(142);
    if (v2_network_start_worker() != EALREADY) _Exit(140);
    if (v2_network_set_link(pdTRUE) != 0 || xGetPhyLinkStatus() != pdTRUE) _Exit(141);
    if (FreeRTOS_GetIPAddress() != FreeRTOS_inet_addr_quick(10,77,0,42)) _Exit(90);
    stage("leased-transport-failure-recovered");
    /* A blocked output is delivered by the worker after the transport drains. */
    while (read(peer, data, sizeof(data)) > 0) {}
    taskENTER_CRITICAL();
    memset(data, 0xcc, 60);
    unsigned worker_fill = 0;
    while (worker_fill < 10000 && write(host_fd, data, 60) == 60) worker_fill++;
    if (!worker_fill || worker_fill == 10000 || (errno != EAGAIN && errno != EWOULDBLOCK)) _Exit(127);
    NetworkBufferDescriptor_t *queued = pxGetNetworkBufferWithDescriptor(64, 0);
    if (!queued) _Exit(128);
    memset(queued->pucEthernetBuffer, 0x5a, 60);
    queued->xDataLength = 60;
    if (v2_network_transmit(queued, pdTRUE) != pdPASS) _Exit(129);
    for (unsigned i = 0; i < worker_fill; ++i)
        if (read(peer, data, sizeof(data)) != 60 || data[0] != 0xcc) _Exit(130);
    taskEXIT_CRITICAL();
    int delivered = 0;
    for (int i = 0; i < 100 && !delivered; ++i) {
        ssize_t n = read(peer, data, sizeof(data));
        if (n == 60 && data[0] == 0x5a && data[59] == 0x5a) delivered = 1;
        if (!delivered) vTaskDelay(1);
    }
    if (!delivered) _Exit(131);
    if (v2_network_stop_worker() != 0) _Exit(126);
    if (v2_network_worker_status() != ENOENT) _Exit(138);
    if (v2_network_stop_worker() != ENOENT) _Exit(132);
    taskENTER_CRITICAL();
    UBaseType_t available = uxGetNumberOfFreeNetworkBuffers();
    NetworkBufferDescriptor_t *buffer = pxGetNetworkBufferWithDescriptor(64, 0);
    if (!buffer) _Exit(91);
    buffer->xDataLength = 5;
    if (v2_network_transmit(buffer, pdFALSE) != pdFAIL) _Exit(92);
    if (uxGetNumberOfFreeNetworkBuffers() != available - 1) _Exit(93);
    if (v2_network_transmit(buffer, pdTRUE) != pdFAIL) _Exit(94);
    if (uxGetNumberOfFreeNetworkBuffers() != available) _Exit(95);
    taskEXIT_CRITICAL();
    uint64_t drops = v2_network_receive_drops();
    if (write(peer, data, 5) != 5 || v2_network_receive() != 3 || v2_network_receive_drops() != drops + 1) _Exit(96);
    /* A full IP queue must delay the received frame, not discard it. */
    vTaskDelay(20);
    vTaskSuspendAll();
    if (uxQueueMessagesWaiting(xNetworkEventQueue) != 0) _Exit(97);
    IPStackEvent_t filler = {eNetworkDownEvent, NULL};
    unsigned filled = 0;
    while (filled < 100 && xQueueSendToBack(xNetworkEventQueue, &filler, 0) == pdPASS) filled++;
    if (filled == 100) _Exit(105);
    if (!filled) _Exit(98);
    memset(data, 0x33, 60);
    if (write(peer, data, 60) != 60 || v2_network_receive() != 2) _Exit(99);
    IPStackEvent_t event;
    if (xQueueReceive(xNetworkEventQueue, &event, 0) != pdPASS || event.eEventType != eNetworkDownEvent) _Exit(100);
    if (v2_network_receive() != 1) _Exit(101);
    for (unsigned i = 1; i < filled; ++i) {
        if (xQueueReceive(xNetworkEventQueue, &event, 0) != pdPASS || event.eEventType != eNetworkDownEvent) _Exit(102);
    }
    if (xQueueReceive(xNetworkEventQueue, &event, 0) != pdPASS || event.eEventType != eNetworkRxEvent) _Exit(103);
    buffer = event.pvData;
    if (!buffer || buffer->xDataLength != 60 || memcmp(buffer->pucEthernetBuffer, data, 60) != 0) _Exit(104);
    vReleaseNetworkBufferAndDescriptor(buffer);
    /* With no free descriptors, the frame must remain unread until retry. */
    NetworkBufferDescriptor_t *held[128];
    unsigned held_count = 0;
    while (held_count < 128 && (held[held_count] = pxGetNetworkBufferWithDescriptor(64, 0)) != NULL) held_count++;
    if (!held_count || held_count == 128) _Exit(106);
    if (write(peer, data, 60) != 60 || v2_network_receive() != 2) _Exit(107);
    vReleaseNetworkBufferAndDescriptor(held[--held_count]);
    if (v2_network_receive() != 1) _Exit(108);
    if (xQueueReceive(xNetworkEventQueue, &event, 0) != pdPASS || event.eEventType != eNetworkRxEvent) _Exit(109);
    buffer = event.pvData;
    if (!buffer || buffer->xDataLength != 60 || memcmp(buffer->pucEthernetBuffer, data, 60) != 0) _Exit(110);
    vReleaseNetworkBufferAndDescriptor(buffer);
    while (held_count) vReleaseNetworkBufferAndDescriptor(held[--held_count]);
    /* Saturate the transport; accepted packets must later arrive in order. */
    while (read(peer, data, sizeof(data)) > 0) {}
    memset(data, 0xcc, 60);
    unsigned transport_fill = 0;
    while (transport_fill < 10000 && write(host_fd, data, 60) == 60) transport_fill++;
    if (!transport_fill || transport_fill == 10000 || (errno != EAGAIN && errno != EWOULDBLOCK)) _Exit(116);
    available = uxGetNumberOfFreeNetworkBuffers();
    uint64_t previous_failures = v2_network_transmit_failures();
    for (unsigned i = 0; i < 65; ++i) {
        buffer = pxGetNetworkBufferWithDescriptor(64, 0);
        if (!buffer) _Exit(117);
        memset(buffer->pucEthernetBuffer, (int)i, 60);
        buffer->xDataLength = 60;
        BaseType_t sent = v2_network_transmit(buffer, i == 0 ? pdFALSE : pdTRUE);
        if ((i < 64 && sent != pdPASS) || (i == 64 && sent != pdFAIL)) _Exit(118);
        if (i == 0) {
            if (uxGetNumberOfFreeNetworkBuffers() != available - 1) _Exit(124);
            memset(buffer->pucEthernetBuffer, 0xff, 60);
            vReleaseNetworkBufferAndDescriptor(buffer);
        }
        if (uxGetNumberOfFreeNetworkBuffers() != available) _Exit(119);
    }
    if (v2_network_transmit_failures() != previous_failures + 1) _Exit(125);
    if (v2_network_flush() != 2) _Exit(120);
    for (unsigned i = 0; i < transport_fill; ++i) {
        if (read(peer, data, sizeof(data)) != 60 || data[0] != 0xcc) _Exit(121);
    }
    if (v2_network_flush() != 0) _Exit(122);
    for (unsigned i = 0; i < 64; ++i) {
        if (read(peer, data, sizeof(data)) != 60 || data[0] != i || data[59] != i) _Exit(123);
    }
    /* Shutdown must release a frame held while the event queue is full. */
    available = uxGetNumberOfFreeNetworkBuffers();
    filled = 0;
    while (filled < 100 && xQueueSendToBack(xNetworkEventQueue, &filler, 0) == pdPASS) filled++;
    if (!filled || filled == 100 || write(peer, data, 60) != 60 || v2_network_receive() != 2) _Exit(111);
    if (uxGetNumberOfFreeNetworkBuffers() != available - 1) _Exit(112);
    if (v2_network_shutdown() != 0) _Exit(143);
    if (uxGetNumberOfFreeNetworkBuffers() != available || v2_network_receive() != -1) _Exit(113);
    if (v2_network_configure(host_fd) != 0 || v2_network_set_link(pdTRUE) != 0) _Exit(115);
    while (filled--) if (xQueueReceive(xNetworkEventQueue, &event, 0) != pdPASS) _Exit(114);
    (void)xTaskResumeAll();
    /* Malformed traffic is counted but must not stop the worker. */
    drops = v2_network_receive_drops();
    if (v2_network_start_worker() != 0 || write(peer, data, 5) != 5) _Exit(133);
    vTaskDelay(20);
    if (v2_network_stop_worker() != 0 || v2_network_receive_drops() != drops + 1) _Exit(134);
    stage("frame-buffer-tests-complete");
    /* Intentional shutdown must stop the worker and prevent stack retries from restarting it. */
    if (v2_network_start_worker() != 0) _Exit(150);
    xNetworkDeInitialise();
    if (v2_network_disable() != 0) _Exit(150);
    if (v2_network_worker_status() != ENOENT || xGetPhyLinkStatus() != pdFALSE ||
        xNetworkInterfaceInitialise() != pdFAIL || v2_network_start_worker() != ECANCELED ||
        v2_network_set_link(pdTRUE) != ECANCELED || xGetPhyLinkStatus() != pdFALSE) _Exit(151);
    vTaskDelay(20);
    if (FreeRTOS_IsNetworkUp() != pdFALSE) _Exit(152);
    if (v2_network_shutdown() != 0 || v2_network_configure(host_fd) != 0 ||
        v2_network_set_link(pdTRUE) != 0) _Exit(153);
    stage("intentional-disable-complete");
    /* Race stack startup against intentional shutdown, then repeat with fresh adapter lifecycles. */
    lifecycle_results = xQueueCreate(2, sizeof(LifecycleResult));
    if (!lifecycle_results) _Exit(160);
    for (int iteration = 0; iteration < 12; ++iteration) {
        if (xTaskCreate(lifecycle_racer, "start-race", 4096, (void *)(intptr_t)0, 2, NULL) != pdPASS ||
            xTaskCreate(lifecycle_racer, "stop-race", 4096, (void *)(intptr_t)1, 2, NULL) != pdPASS) _Exit(161);
        for (int j = 0; j < 2; ++j) {
            LifecycleResult outcome;
            if (xQueueReceive(lifecycle_results, &outcome, 2000) != pdPASS ||
                (outcome.operation == 1 && outcome.result != 0) ||
                (outcome.operation == 0 && outcome.result != pdPASS && outcome.result != pdFAIL)) _Exit(162);
        }
        if (v2_network_worker_status() != ENOENT || v2_network_start_worker() != ECANCELED ||
            xGetPhyLinkStatus() != pdFALSE || v2_network_shutdown() != 0 ||
            v2_network_configure(host_fd) != 0 || v2_network_set_link(pdTRUE) != 0) _Exit(163);
    }
    stage("lifecycle-races-complete");
    vQueueDelete(lifecycle_results);
    /* A broken descriptor is a terminal I/O error, not a malformed frame. */
    if (v2_network_start_worker() != 0 || close(host_fd) != 0) _Exit(135);
    vTaskDelay(20);
    if (v2_network_worker_status() != EIO) _Exit(139);
    if (v2_network_has_dhcp_lease() != pdFALSE) _Exit(164);
    if (v2_network_stop_worker() != EIO) _Exit(136);
    if (v2_network_shutdown() != 0) _Exit(144);
    /* The firmware's void shutdown hook must report a failed worker. */
    int transport[2], errors[2];
    if (socketpair(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, transport) != 0 ||
        pipe(errors) != 0) _Exit(154);
    if (v2_network_configure(transport[0]) != 0 || v2_network_set_link(pdTRUE) != 0 ||
        v2_network_start_worker() != 0 || close(transport[0]) != 0) _Exit(155);
    vTaskDelay(20);
    int old_stderr = dup(STDERR_FILENO);
    if (old_stderr < 0 || dup2(errors[1], STDERR_FILENO) < 0) _Exit(156);
    xNetworkDeInitialise();
    if (dup2(old_stderr, STDERR_FILENO) < 0) _Exit(157);
    close(old_stderr); close(errors[1]);
    char diagnostic[128] = {0};
    ssize_t n = read(errors[0], diagnostic, sizeof(diagnostic) - 1);
    close(errors[0]); close(transport[1]);
    if (n <= 0 || strstr(diagnostic, "host network shutdown failed") == NULL ||
        v2_network_worker_status() != ENOENT || v2_network_start_worker() != ECANCELED ||
        v2_network_shutdown() != 0) _Exit(158);
    /* Broken observation must fail closed, even when the last carrier was up.
       An invalid boolean result is as unsafe as a failed kernel query. */
    for (int mode = -1; mode <= 2; mode += 3) {
        int observation_transport[2];
        if (socketpair(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0,
                       observation_transport) != 0) _Exit(181);
        atomic_store(&observed_carrier, mode);
        if (v2_network_configure(observation_transport[0]) != 0 ||
            v2_network_set_link(pdTRUE) != 0 ||
            v2_network_observe_link(NULL, &observed_carrier) != EINVAL ||
            v2_network_observe_link(read_observed_carrier, &observed_carrier) != 0 ||
            v2_network_start_worker() != 0) _Exit(182);
        if (v2_network_observe_link(NULL, NULL) != EBUSY) _Exit(183);
        for (int i = 0; i < 100 && v2_network_worker_status() != EIO; ++i) vTaskDelay(1);
        if (v2_network_worker_status() != EIO || xGetPhyLinkStatus() != pdFALSE ||
            v2_network_has_dhcp_lease() != pdFALSE || v2_network_stop_worker() != EIO ||
            v2_network_shutdown() != 0) _Exit(184);
        close(observation_transport[0]); close(observation_transport[1]);
    }
    atomic_store(&monitor_completed, 1);
    vTaskEndScheduler();
    abort();
}

int main(void) {
    stage("prepare-started");
    const uint8_t expected_octets[] = {192, 0, 2, 129};
    uint8_t actual_octets[4];
    inet_addr_convert(FreeRTOS_inet_addr_quick(192, 0, 2, 129), actual_octets);
    if (memcmp(actual_octets, expected_octets, sizeof(actual_octets)) != 0) return 22;
    int fd[2];
    if (v2_network_start_worker() != ENODEV) return 10;
    if (xGetPhyLinkStatus() != pdFALSE || xNetworkInterfaceInitialise() != pdFAIL) return 12;
    if (v2_network_configure(-1) != EBADF) return 5;
    if (socketpair(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0, fd) != 0) return 6;
    if (v2_network_configure(fd[0]) != EINVAL) return 7;
    close(fd[0]); close(fd[1]);
    if (socketpair(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, fd) != 0) return 1;
    if (v2_network_configure(fd[0]) != 0) return 4;
    if (v2_network_configure(fd[0]) != EALREADY) return 8;
    if (xGetPhyLinkStatus() != pdFALSE) return 13;
    if (v2_network_set_link(pdTRUE) != 0 || xGetPhyLinkStatus() != pdTRUE) return 14;
    host_fd = fd[0];
    peer = fd[1];
    if (v2_network_has_dhcp_lease() != pdFALSE) return 17;
    if (test_firmware_network_start()) return 16;
    if (v2_network_shutdown() != 0) return 18;
    const uint8_t invalid_mac[6] = {1, 9, 8, 7, 6, 5};
    uint8_t actual_mac[6];
    if (v2_network_prepare(fd[0], NULL, pdTRUE) != EINVAL ||
        v2_network_prepare(fd[0], invalid_mac, pdTRUE) != EINVAL ||
        v2_network_prepare(fd[0], expected_mac, 2) != EINVAL ||
        v2_network_prepare(-1, expected_mac, pdTRUE) != EBADF ||
        v2_host_network_mac(actual_mac)) return 19;
    int sd_fd = open(".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (sd_fd < 3) return 21;
    char fd_string[32], sd_string[32];
    snprintf(fd_string, sizeof(fd_string), "%d", fd[0]);
    snprintf(sd_string, sizeof(sd_string), "%d", sd_fd);
    char *valid[] = {"smoothie-v2", fd_string, "02:09:08:07:06:05", "up", sd_string, NULL};
    char *invalid[] = {"smoothie-v2", fd_string, "01:09:08:07:06:05", "up", sd_string, NULL};
    char *invalid_link[] = {"smoothie-v2", fd_string, "02:09:08:07:06:05", "unknown", sd_string, NULL};
    char *not_directory[] = {"smoothie-v2", fd_string, "02:09:08:07:06:05", "up", fd_string, NULL};
    if (v2_host_startup_prepare(4, valid) != EINVAL ||
        v2_host_startup_prepare(5, invalid) != EINVAL ||
        v2_host_startup_prepare(5, invalid_link) != EINVAL ||
        v2_host_startup_prepare(5, not_directory) != ENOTDIR ||
        v2_host_sd_root() != -1 || v2_host_network_mac(actual_mac)) return 20;
    if (v2_host_startup_prepare(5, valid) != 0 || v2_host_sd_root() != sd_fd ||
        !v2_host_network_mac(actual_mac) || memcmp(actual_mac, expected_mac, 6) != 0 ||
        xGetPhyLinkStatus() != pdTRUE || v2_network_prepare(fd[0], expected_mac, pdTRUE) != EALREADY) return 15;
    if (v2_network_set_link(pdFALSE) != 0) return 24;
    atomic_store(&observed_carrier, 0);
    if (v2_network_observe_link(read_observed_carrier, &observed_carrier) != 0) return 25;
    if (!test_firmware_network_start()) return 2;
    if (xTaskCreate(monitor, "monitor", 16384, NULL, 1, NULL) != pdPASS) return 3;
    stage("scheduler-starting");
    vTaskStartScheduler();
    close(fd[0]); close(fd[1]);
    if (!atomic_load(&monitor_completed)) {
        fprintf(stderr, "network test scheduler returned before monitor completed\n");
        return 23;
    }
    puts("{\"type\":\"result\",\"network_monitor_completed\":true}");
    return 0;
}
