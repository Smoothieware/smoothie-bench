#include <cstdio>
#include <atomic>
extern std::atomic<bool> config_error_detected;
extern "C" void setup_xprintf();

int main()
{
    setup_xprintf();
    if (config_error_detected || std::printf("WARNING: %s\n", "test") < 0 || config_error_detected) return 1;
    if (std::printf("ERROR: %s\n", "test") < 0 || !config_error_detected) return 2;
    return 0;
}
