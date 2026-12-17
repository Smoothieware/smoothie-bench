#include "v2_host_timer_driver.h"

#include <chrono>
#include <cstdint>
#include <cstdio>
#include <ctime>
#include <mutex>

namespace {
using Clock = std::chrono::steady_clock;
std::mutex clock_mutex;
bool initialized = false;
std::time_t base_utc = 0;
Clock::time_point base_tick;
}

extern "C" int rtc_init()
{
    smoothie::server::TaskLock lock(clock_mutex);
    if (!initialized) {
        const std::time_t now = std::time(nullptr);
        if (now == static_cast<std::time_t>(-1)) return 0;
        base_utc = now;
        base_tick = Clock::now();
        initialized = true;
    }
    return 1;
}

extern "C" int rtc_setdatetime(uint8_t year, uint8_t month, uint8_t day, uint8_t weekday,
                               uint8_t hour, uint8_t minute, uint8_t second)
{
    if (year > 99 || month < 1 || month > 12 || day < 1 || day > 31 || weekday < 1 || weekday > 7 ||
        hour > 23 || minute > 59 || second > 59) return 0;
    std::tm requested{};
    requested.tm_year = 100 + year;
    requested.tm_mon = month - 1;
    requested.tm_mday = day;
    requested.tm_hour = hour;
    requested.tm_min = minute;
    requested.tm_sec = second;
    std::tm normalized = requested;
    const std::time_t timestamp = timegm(&normalized);
    if (timestamp == static_cast<std::time_t>(-1) || normalized.tm_year != requested.tm_year ||
        normalized.tm_mon != requested.tm_mon || normalized.tm_mday != requested.tm_mday ||
        normalized.tm_hour != requested.tm_hour || normalized.tm_min != requested.tm_min ||
        normalized.tm_sec != requested.tm_sec) return 0;
    smoothie::server::TaskLock lock(clock_mutex);
    if (!initialized) return 0;
    base_utc = timestamp;
    base_tick = Clock::now();
    return 1;
}

extern "C" void rtc_get_datetime(char *buffer, size_t size)
{
    if (!buffer || size == 0) return;
    std::time_t current;
    {
        smoothie::server::TaskLock lock(clock_mutex);
        if (!initialized) { buffer[0] = '\0'; return; }
        current = base_utc + std::chrono::duration_cast<std::chrono::seconds>(Clock::now() - base_tick).count();
    }
    std::tm broken{};
    if (!gmtime_r(&current, &broken)) { buffer[0] = '\0'; return; }
    std::snprintf(buffer, size, "%04d-%02d-%02d %02d:%02d:%02d", broken.tm_year + 1900,
                  broken.tm_mon + 1, broken.tm_mday, broken.tm_hour, broken.tm_min, broken.tm_sec);
}
