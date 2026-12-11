#include "v2_host_startup.h"
#include <sys/stat.h>

// The supervisor supplies an already-open per-instance directory. Mounting
// the FatFs view remains the firmware's responsibility after this check.
extern "C" bool setup_sdmmc()
{
    struct stat info{};
    const int descriptor = v2_host_sd_root();
    return descriptor >= 0 && fstat(descriptor, &info) == 0 && S_ISDIR(info.st_mode);
}
