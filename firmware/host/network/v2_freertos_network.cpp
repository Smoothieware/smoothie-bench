#include "v2_freertos_network.h"
#include "v2_network_identity.h"
#include "tap_frame_io.h"

extern "C" {
#include "FreeRTOS_IP_Private.h"
#include "FreeRTOS_DHCP.h"
#include "NetworkBufferManagement.h"
#include "task.h"
#include "semphr.h"
}

#include <array>
#include <cerrno>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <new>
#include <optional>

namespace {
constexpr std::size_t max_frame = 1518;
constexpr std::size_t transmit_capacity = 64;
struct TransmitFrame {
    std::array<std::uint8_t, max_frame> bytes;
    std::size_t size;
};
std::optional<smoothie::server::TapFrameIO> interface;
NetworkBufferDescriptor_t *pending_receive = nullptr;
std::array<TransmitFrame, transmit_capacity> pending_transmit;
std::size_t transmit_head = 0;
std::size_t transmit_count = 0;
std::uint64_t transmit_failures = 0;
std::uint64_t receive_drops = 0;
SemaphoreHandle_t worker_done = nullptr;
SemaphoreHandle_t lifecycle_mutex = nullptr;
bool worker_stop = false;
bool worker_failed = false;
bool worker_present = false;
bool owner_link_up = false;
bool network_disabled = false;
int (*link_observer)(void *, BaseType_t *) = nullptr;
void *link_context = nullptr;

void update_link(BaseType_t up)
{
    taskENTER_CRITICAL();
    const bool changed = owner_link_up != (up == pdTRUE);
    owner_link_up = up == pdTRUE;
    taskEXIT_CRITICAL();
    if (changed && up == pdFALSE && xIPIsNetworkTaskReady() == pdTRUE)
        FreeRTOS_NetworkDown();
}

struct LifecycleLock {
    bool locked;
    LifecycleLock() : locked(lifecycle_mutex && xSemaphoreTake(lifecycle_mutex, portMAX_DELAY) == pdTRUE) {}
    ~LifecycleLock() { if (locked) xSemaphoreGive(lifecycle_mutex); }
};

void network_worker(void *)
{
    TickType_t last_observation = xTaskGetTickCount();
    bool first_observation = true;
    for (;;) {
        taskENTER_CRITICAL();
        bool stop = worker_stop;
        taskEXIT_CRITICAL();
        if (stop) break;
        const TickType_t now = xTaskGetTickCount();
        const TickType_t interval = pdMS_TO_TICKS(100) ? pdMS_TO_TICKS(100) : 1;
        if (link_observer && (first_observation || now - last_observation >= interval)) {
            first_observation = false;
            last_observation = now;
            BaseType_t up = pdFALSE;
            const int error = link_observer(link_context, &up);
            if (error || (up != pdTRUE && up != pdFALSE)) {
                update_link(pdFALSE);
                taskENTER_CRITICAL();
                worker_failed = true;
                taskEXIT_CRITICAL();
                break;
            }
            update_link(up);
        }
        if (v2_network_receive() < 0 || v2_network_flush() < 0) {
            taskENTER_CRITICAL();
            worker_failed = true;
            taskEXIT_CRITICAL();
            break;
        }
        vTaskDelay(1);
    }
    xSemaphoreGive(worker_done);
    vTaskDelete(nullptr);
}

int queue_pending_receive()
{
    IPStackEvent_t event = {eNetworkRxEvent, pending_receive};
    if (xSendEventStructToIPTask(&event, 0) != pdPASS) return 2;
    pending_receive = nullptr;
    return 1;
}

int stop_worker_locked()
{
    if (!worker_done) return ENOENT;
    taskENTER_CRITICAL();
    worker_stop = true;
    taskEXIT_CRITICAL();
    TickType_t timeout = pdMS_TO_TICKS(2000);
    if (xSemaphoreTake(worker_done, timeout ? timeout : 1) != pdPASS) return ETIMEDOUT;
    vSemaphoreDelete(worker_done);
    worker_done = nullptr;
    taskENTER_CRITICAL();
    int result = worker_failed ? EIO : 0;
    worker_present = false;
    taskEXIT_CRITICAL();
    return result;
}

int start_worker_locked()
{
    if (!interface) return ENODEV;
    if (network_disabled) return ECANCELED;
    if (worker_done) return EALREADY;
    worker_done = xSemaphoreCreateBinary();
    if (!worker_done) return ENOMEM;
    worker_stop = false;
    worker_failed = false;
    taskENTER_CRITICAL();
    worker_present = true;
    taskEXIT_CRITICAL();
    if (xTaskCreate(network_worker, "v2-net", configMINIMAL_STACK_SIZE, nullptr, 1, nullptr) != pdPASS) {
        taskENTER_CRITICAL();
        worker_present = false;
        taskEXIT_CRITICAL();
        vSemaphoreDelete(worker_done);
        worker_done = nullptr;
        return ENOMEM;
    }
    return 0;
}
}

extern "C" int v2_network_start_worker(void)
{
    if (!lifecycle_mutex) return ENODEV;
    LifecycleLock lock;
    return lock.locked ? start_worker_locked() : EIO;
}

extern "C" int v2_network_stop_worker(void)
{
    if (!lifecycle_mutex) return ENOENT;
    LifecycleLock lock;
    return lock.locked ? stop_worker_locked() : EIO;
}

extern "C" int v2_network_disable(void)
{
    if (!lifecycle_mutex) return ENODEV;
    LifecycleLock lock;
    if (!lock.locked) return EIO;
    if (!interface) return ENODEV;
    network_disabled = true;
    taskENTER_CRITICAL();
    owner_link_up = false;
    taskEXIT_CRITICAL();
    int result = stop_worker_locked();
    if (FreeRTOS_IsNetworkUp() == pdTRUE) FreeRTOS_NetworkDown();
    return result == ENOENT ? 0 : result;
}

extern "C" int setup_network_hal(void)
{
    if (!lifecycle_mutex) return 0;
    LifecycleLock lock;
    if (!lock.locked || !interface || network_disabled) return 0;
    uint8_t mac[6];
    return v2_host_network_mac(mac) ? 1 : 0;
}

extern "C" void xNetworkDeInitialise(void)
{
    const int error = v2_network_disable();
    if (error != 0) std::fprintf(stderr, "ERROR: host network shutdown failed: %d\n", error);
}

extern "C" int v2_network_worker_status(void)
{
    taskENTER_CRITICAL();
    int result = !worker_present ? ENOENT : worker_failed ? EIO : 0;
    taskEXIT_CRITICAL();
    return result;
}

extern "C" int v2_network_configure(int descriptor)
{
    if (!lifecycle_mutex) {
        lifecycle_mutex = xSemaphoreCreateMutex();
        if (!lifecycle_mutex) return ENOMEM;
    }
    LifecycleLock lock;
    if (!lock.locked) return EIO;
    if (interface.has_value()) return EALREADY;
    int flags = fcntl(descriptor, F_GETFL);
    if (flags < 0) return errno;
    if ((flags & O_NONBLOCK) == 0) return EINVAL;
    interface.emplace(descriptor, max_frame);
    network_disabled = false;
    return 0;
}

extern "C" int v2_network_observe_link(int (*observe)(void *, BaseType_t *), void *context)
{
    if (!lifecycle_mutex) return ENODEV;
    LifecycleLock lock;
    if (!lock.locked) return EIO;
    if (!interface) return ENODEV;
    if (network_disabled) return ECANCELED;
    if (worker_present) return EBUSY;
    if (!observe && context) return EINVAL;
    link_observer = observe;
    link_context = context;
    return 0;
}

extern "C" int v2_network_set_link(BaseType_t up)
{
    if (up != pdTRUE && up != pdFALSE) return EINVAL;
    if (!lifecycle_mutex) return ENODEV;
    LifecycleLock lock;
    if (!lock.locked) return EIO;
    if (!interface) return ENODEV;
    if (network_disabled) return ECANCELED;
    update_link(up);
    return 0;
}

extern "C" int v2_network_prepare(int descriptor, const uint8_t *mac, BaseType_t link_up)
{
    if (!mac || (mac[0] & 3) != 2 || (link_up != pdTRUE && link_up != pdFALSE)) return EINVAL;
    uint8_t existing[6];
    if (v2_host_network_mac(existing)) return EALREADY;
    int error = v2_network_configure(descriptor);
    if (error) return error;
    error = v2_network_set_link(link_up);
    if (!error && !v2_host_network_set_mac(mac)) error = EALREADY;
    if (error) v2_network_shutdown();
    return error;
}

extern "C" BaseType_t xGetPhyLinkStatus(void)
{
    taskENTER_CRITICAL();
    bool up = owner_link_up && (!worker_present || !worker_failed);
    taskEXIT_CRITICAL();
    return up ? pdTRUE : pdFALSE;
}

extern "C" int v2_network_observe_stack(NetworkStackObservation *observation)
{
    if (!observation) return EINVAL;
    *observation = NetworkStackObservation{};
    uint32_t address = 0, netmask = 0, gateway = 0, dns = 0;
    taskENTER_CRITICAL();
    observation->owner_link_up = owner_link_up;
    observation->worker_present = worker_present;
    observation->worker_failed = worker_failed;
    observation->stack_up = !network_disabled && FreeRTOS_IsNetworkUp() == pdTRUE;
    observation->dhcp_leased = eGetDHCPState() == eLeasedAddress;
    FreeRTOS_GetAddressConfiguration(&address, &netmask, &gateway, &dns);
    taskEXIT_CRITICAL();
    // FreeRTOS keeps addresses in network byte order.
    observation->ipv4_address = FreeRTOS_ntohl(address);
    observation->ipv4_netmask = FreeRTOS_ntohl(netmask);
    observation->ipv4_gateway = FreeRTOS_ntohl(gateway);
    return 0;
}

extern "C" BaseType_t v2_network_has_dhcp_lease(void)
{
    taskENTER_CRITICAL();
    BaseType_t leased = owner_link_up && worker_present && !worker_failed && !network_disabled &&
        FreeRTOS_IsNetworkUp() == pdTRUE && eGetDHCPState() == eLeasedAddress ? pdTRUE : pdFALSE;
    taskEXIT_CRITICAL();
    return leased;
}

extern "C" BaseType_t xNetworkInterfaceInitialise(void)
{
    if (!lifecycle_mutex) return pdFAIL;
    LifecycleLock lock;
    if (!lock.locked || !interface || network_disabled) return pdFAIL;
    int status = v2_network_worker_status();
    if (status == ENOENT) status = start_worker_locked();
    if (status != 0) return pdFAIL;
    return xGetPhyLinkStatus();
}

extern "C" int v2_network_receive(void)
{
    if (!interface) return -1;
    if (xGetPhyLinkStatus() == pdFALSE) {
        // Only this receive caller owns pending_receive. Drain down-link input
        // without handing stale frames to the stack or retaining buffer leases.
        if (pending_receive) {
            vReleaseNetworkBufferAndDescriptor(pending_receive);
            pending_receive = nullptr;
        }
        try {
            const auto frame = interface->receive();
            if (frame.status == smoothie::server::FrameStatus::WouldBlock) return 0;
            if (frame.status == smoothie::server::FrameStatus::Error ||
                frame.status == smoothie::server::FrameStatus::Closed) return -1;
            taskENTER_CRITICAL();
            ++receive_drops;
            taskEXIT_CRITICAL();
            return 3;
        } catch (const std::bad_alloc &) {
            return -1;
        }
    }
    if (pending_receive) return queue_pending_receive();
    auto *buffer = pxGetNetworkBufferWithDescriptor(max_frame, 0);
    if (!buffer) return 2;
    try {
        auto frame = interface->receive();
        if (frame.status != smoothie::server::FrameStatus::Frame) {
            vReleaseNetworkBufferAndDescriptor(buffer);
            if (frame.status == smoothie::server::FrameStatus::Malformed || frame.status == smoothie::server::FrameStatus::TooLarge) {
                taskENTER_CRITICAL();
                ++receive_drops;
                taskEXIT_CRITICAL();
                return 3;
            }
            return frame.status == smoothie::server::FrameStatus::WouldBlock ? 0 : -1;
        }
        std::memcpy(buffer->pucEthernetBuffer, frame.frame.data(), frame.frame.size());
        buffer->xDataLength = frame.frame.size();
        pending_receive = buffer;
        return queue_pending_receive();
    } catch (const std::bad_alloc &) {
        vReleaseNetworkBufferAndDescriptor(buffer);
        return -1;
    }
}

extern "C" uint64_t v2_network_receive_drops(void)
{
    taskENTER_CRITICAL();
    uint64_t result = receive_drops;
    taskEXIT_CRITICAL();
    return result;
}

extern "C" int v2_network_shutdown(void)
{
    if (!lifecycle_mutex) return 0;
    LifecycleLock lock;
    if (!lock.locked) return EIO;
    taskENTER_CRITICAL();
    bool running = worker_present;
    taskEXIT_CRITICAL();
    if (running) return EBUSY;
    if (pending_receive) {
        vReleaseNetworkBufferAndDescriptor(pending_receive);
        pending_receive = nullptr;
    }
    transmit_head = 0;
    transmit_count = 0;
    taskENTER_CRITICAL();
    owner_link_up = false;
    taskEXIT_CRITICAL();
    interface.reset();
    link_observer = nullptr;
    link_context = nullptr;
    return 0;
}

extern "C" int v2_network_flush(void)
{
    int result = 0;
    taskENTER_CRITICAL();
    if (!interface) result = -1;
    if (!owner_link_up) {
        transmit_failures += transmit_count;
        transmit_head = 0;
        transmit_count = 0;
    }
    while (interface && transmit_count) {
        const auto &frame = pending_transmit[transmit_head];
        auto sent = interface->send(frame.bytes.data(), frame.size);
        if (sent.status != smoothie::server::FrameStatus::Frame) {
            result = sent.status == smoothie::server::FrameStatus::WouldBlock ? 2 : -1;
            break;
        }
        transmit_head = (transmit_head + 1) % transmit_capacity;
        --transmit_count;
    }
    taskEXIT_CRITICAL();
    return result;
}

extern "C" BaseType_t v2_network_transmit(NetworkBufferDescriptor_t *buffer, BaseType_t release)
{
    BaseType_t result = pdFAIL;
    taskENTER_CRITICAL();
    if (buffer && interface && owner_link_up && buffer->pucEthernetBuffer && buffer->xDataLength >= 14 && buffer->xDataLength <= max_frame) {
        bool queue_frame = transmit_count != 0;
        if (!queue_frame) {
            auto sent = interface->send(buffer->pucEthernetBuffer, buffer->xDataLength);
            if (sent.status == smoothie::server::FrameStatus::Frame) result = pdPASS;
            else if (sent.status == smoothie::server::FrameStatus::WouldBlock) queue_frame = true;
        }
        if (queue_frame && transmit_count < transmit_capacity) {
            auto &frame = pending_transmit[(transmit_head + transmit_count) % transmit_capacity];
            std::memcpy(frame.bytes.data(), buffer->pucEthernetBuffer, buffer->xDataLength);
            frame.size = buffer->xDataLength;
            ++transmit_count;
            result = pdPASS;
        }
    }
    if (result == pdFAIL) ++transmit_failures;
    taskEXIT_CRITICAL();
    if (buffer && release != pdFALSE) vReleaseNetworkBufferAndDescriptor(buffer);
    return result;
}

extern "C" uint64_t v2_network_transmit_failures(void)
{
    taskENTER_CRITICAL();
    uint64_t result = transmit_failures;
    taskEXIT_CRITICAL();
    return result;
}

extern "C" BaseType_t xNetworkInterfaceOutput(NetworkBufferDescriptor_t *const buffer, BaseType_t release)
{
    return v2_network_transmit(buffer, release);
}
