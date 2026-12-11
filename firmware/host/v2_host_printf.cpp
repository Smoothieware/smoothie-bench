#include <cstdarg>
#include <atomic>
#include <cstdio>
#include <cstring>

// Firmware checks this after configuration. The embedded printf wrapper sets
// it for messages whose format begins with ERROR:, so preserve that contract.
std::atomic<bool> config_error_detected{false};

extern "C" void setup_xprintf() {}

extern "C" int __wrap_printf(const char *format, ...)
{
    va_list arguments;
    va_start(arguments, format);
    const int count = std::vfprintf(stdout, format, arguments);
    va_end(arguments);
    if (count >= 6 && std::strncmp(format, "ERROR:", 6) == 0) config_error_detected = true;
    return count;
}
