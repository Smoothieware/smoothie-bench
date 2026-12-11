#include <cerrno>
#include <cstdint>
#include <cstdlib>
#include <sys/random.h>

extern "C" {
#include "FreeRTOS.h"
#include "FreeRTOS_IP.h"
}

extern "C" BaseType_t xApplicationGetRandomNumber(uint32_t *value)
{
    if (!value) return pdFALSE;
    uint32_t result = 0;
    auto *bytes = reinterpret_cast<unsigned char *>(&result);
    size_t offset = 0;
    while (offset < sizeof(result)) {
        const ssize_t count = getrandom(bytes + offset, sizeof(result) - offset, 0);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return pdFALSE;
        offset += static_cast<size_t>(count);
    }
    *value = result;
    return pdTRUE;
}

extern "C" uint32_t ulApplicationGetNextSequenceNumber(uint32_t, uint16_t, uint32_t, uint16_t)
{
    uint32_t result = 0;
    if (xApplicationGetRandomNumber(&result) == pdFALSE) std::abort();
    return result;
}
