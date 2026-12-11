#include <fcntl.h>
#include <unistd.h>

static int descriptor = -1;
extern "C" int v2_host_sd_root() { return descriptor; }
extern "C" bool setup_sdmmc();

int main()
{
    if (setup_sdmmc()) return 1;
    descriptor = open("output/card", O_RDONLY | O_DIRECTORY);
    if (descriptor < 0 || !setup_sdmmc()) return 2;
    close(descriptor);
    if (setup_sdmmc()) return 3;
    descriptor = open("output/regular-file", O_CREAT | O_RDONLY, 0600);
    if (descriptor < 0 || setup_sdmmc()) return 4;
    close(descriptor);
    return 0;
}
