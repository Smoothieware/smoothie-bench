#include "v2_module_registry.h"

using ModuleCreator = bool (*)(ConfigReader &);
extern "C" {
extern ModuleCreator __start_registered_modules[];
extern ModuleCreator __stop_registered_modules[];
}

namespace smoothie::server {
void v2_load_registered_modules(ConfigReader &config)
{
    for (auto creator = __start_registered_modules; creator != __stop_registered_modules; ++creator)
        (*creator)(config);
}
}
