#include <smoothie/v2/thermal_config.h>
#include "v2_simulation_ini.h"
#include "v2_host_startup.h"
#include "sd_open.h"
#include <smoothie/v2/model_ini.h>
#include "v2_thermal_runtime.h"
#include "ConfigReader.h"
#include "Dispatcher.h"
#include "OutputStream.h"
#include "Module.h"
#include "FreeRTOS.h"
#include "task.h"
#include <ext/stdio_filebuf.h>
#include <cerrno>
#include <cstdio>
#include <map>
#include <set>
#include <sstream>
#include <unistd.h>

namespace smoothie::server {
namespace {
struct SchedulerHold {
    SchedulerHold() { vTaskSuspendAll(); }
    ~SchedulerHold() { xTaskResumeAll(); }
};
}
// simulation.ini holds only a [thermal] section (mechanical model removed, AB-13c).
bool v2_configure_simulation_ini(ConfigReader& reader)
{
    auto file = open_sd_file(v2_host_sd_root(), "/sd/simulation.ini", SdOpenMode::Read);
    if (file.fd < 0) {
        if (file.error == ENOENT) {
            std::printf("INFO: no simulation.ini; no synthetic heaters\n");
            return true;
        }
        std::printf("ERROR: simulation.ini cannot be opened (error %d)\n", file.error);
        return false;
    }
    __gnu_cxx::stdio_filebuf<char> buffer(file.fd, std::ios::in);
    if (!buffer.is_open()) {
        close(file.fd);
        std::printf("ERROR: simulation.ini stream cannot be opened\n");
        return false;
    }
    std::istream stream(&buffer);
    std::map<std::string, std::string> sections;
    if (!smoothie::v2::read_model_ini(stream, {"axis", "switch", "probe", "thermal"}, sections)) {
        std::printf("ERROR: invalid or excessive simulation.ini syntax\n");
        return false;
    }
    for (const char* removed : {"axis", "switch", "probe"}) {
        const auto found = sections.find(removed);
        if (found != sections.end() && !found->second.empty()) {
            std::printf("ERROR: simulation.ini section [%s] is not supported (mechanical model removed)\n", removed);
            return false;
        }
    }
    const auto thermal = sections.find("thermal");
    if (thermal == sections.end()) return true;
    std::istringstream thermal_stream(thermal->second);
    ConfigReader thermal_reader(thermal_stream);
    auto config = smoothie::v2::read_thermal_configuration(thermal_reader);
    if (!config.error.empty()) {
        std::printf("ERROR: machine model configuration failed: %s\n", config.error.c_str());
        return false;
    }
    SchedulerHold hold;
    if (!config.bindings.empty()) {
        const auto mapping_error = v2::validate_thermal_bindings(reader, config.bindings);
        if (!mapping_error.empty()) {
            std::printf("ERROR: %s\n", mapping_error.c_str());
            return false;
        }
        if (!v2_thermal_start(config.bindings)) {
            std::printf("ERROR: separate thermal model failed; check mappings and conflicting legacy configuration\n");
            return false;
        }
        std::printf("INFO: synthetic thermal feedback enabled from simulation.ini (%zu channels)\n", config.bindings.size());
    }
    return true;
}
}
