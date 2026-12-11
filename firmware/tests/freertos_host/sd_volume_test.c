#include "FreeRTOS.h"
#include "task.h"
#include "queue.h"
#include "v2_sd_volume.h"
#include "v2_sd_stdio.h"
#include "ff.h"
_Static_assert(sizeof(DWORD) == 4, "FatFs DWORD must remain 32 bit on the host");
_Static_assert(sizeof(LONG) == 4, "FatFs LONG must remain 32 bit on the host");
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
extern int v2_cpp_stream_test(void);
static QueueHandle_t results;
static int firmware_sd_fd = -1;
int v2_host_sd_root(void) { return firmware_sd_fd; }
static void concurrent_worker(void *arg)
{
    int id = (int)(intptr_t)arg;
    char path[64];
    for (int i = 0; i < 16; ++i) {
        if (v2_sd_volume_chdir(id == 1 ? "/jobs/done" : "/jobs/rooted") != 0) _Exit(6);
        taskYIELD();
        snprintf(path, sizeof(path), "worker%d-%d", id, i);
        if (v2_sd_volume_mkdir(path) != 0) _Exit(6);
        taskYIELD();
    }
    if (xQueueSend(results, &id, 1000) != pdPASS) _Exit(7);
    vTaskDelete(NULL);
}
static void exercise(void *unused)
{
    (void)unused;
    if (v2_sd_volume_mkdir("/sd/jobs") || v2_sd_volume_chdir("/jobs") ||
        v2_sd_volume_mkdir("new") || v2_sd_volume_rename("new", "done") ||
        v2_sd_volume_mkdir("done") != EEXIST ||
        v2_sd_volume_chdir("missing") != ENOENT ||
        v2_sd_volume_mkdir("../../outside") != EACCES ||
        v2_sd_volume_chdir("/") || v2_sd_volume_mkdir("/jobs/rooted") ||
        v2_sd_volume_chdir("/jobs/done")) _Exit(2);
    results = xQueueCreate(2, sizeof(int));
    if (!results || xTaskCreate(concurrent_worker, "one", 16384, (void *)(intptr_t)1, 1, NULL) != pdPASS ||
        xTaskCreate(concurrent_worker, "two", 16384, (void *)(intptr_t)2, 1, NULL) != pdPASS) _Exit(8);
    int first, second;
    if (xQueueReceive(results, &first, 2000) != pdPASS || xQueueReceive(results, &second, 2000) != pdPASS ||
        first == second) _Exit(9);
    for (int id = 1; id <= 2; ++id) for (int i = 0; i < 16; ++i) {
        char first_path[100], second_path[100];
        snprintf(first_path, sizeof(first_path), "output/card/jobs/done/worker%d-%d", id, i);
        snprintf(second_path, sizeof(second_path), "output/card/jobs/rooted/worker%d-%d", id, i);
        if ((access(first_path, F_OK) == 0) == (access(second_path, F_OK) == 0)) _Exit(11);
    }
    if (v2_sd_volume_mkdir("/jobs/working") || v2_sd_volume_mkdir("/jobs/working/sub") ||
        v2_sd_volume_chdir("/jobs/working/sub") ||
        v2_sd_volume_rename("/jobs/working", "/jobs/moved") || v2_sd_volume_mkdir("inside") ||
        access("output/card/jobs/moved/sub/inside", F_OK) ||
        v2_sd_volume_shutdown() || v2_sd_volume_mkdir("x") != ENODEV) _Exit(9);
    vQueueDelete(results);
    FATFS volume;
    FILINFO info;
    FATFS *reported_fs = NULL;
    DWORD free_clusters = 0;
    DIR directory;
    FIL fat_file;
    UINT transferred;
    char bytes[8];
    firmware_sd_fd = open("output/card", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (firmware_sd_fd < 0 || f_mount(&volume, "sd", 2) != FR_OK || close(firmware_sd_fd) ||
        f_getfree("/sd", &free_clusters, &reported_fs) != FR_OK || reported_fs != &volume ||
        !free_clusters || reported_fs->csize != 1 ||
        f_mkdir("/sd/jobs/fat") != FR_OK || f_chdir("/jobs/fat") != FR_OK ||
        f_mkdir("child") != FR_OK || f_stat("child", &info) != FR_OK || !(info.fattrib & AM_DIR) || info.fsize != 0 ||
        f_stat("child", NULL) != FR_OK || f_stat("missing", &info) != FR_NO_FILE ||
        f_rename("child", "renamed") != FR_OK ||
        f_mkdir("renamed") != FR_EXIST || f_chdir("missing") != FR_NO_PATH ||
        f_mkdir("../../../escape") != FR_DENIED || f_mount(NULL, "sd", 0) != FR_OK ||
        f_mkdir("/jobs/no-card") != FR_NOT_READY) _Exit(10);
    firmware_sd_fd = open("output/card", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (firmware_sd_fd < 0 || f_mount(&volume, "sd", 1) != FR_OK || close(firmware_sd_fd)) _Exit(12);
    if (f_mkdir("/jobs/enum") != FR_OK || f_mkdir("/jobs/enum/one") != FR_OK ||
        f_mkdir("/jobs/enum/two") != FR_OK || f_opendir(&directory, "/jobs/enum") != FR_OK) _Exit(14);
    int entries = 0, names = 0;
    for (;;) {
        if (f_readdir(&directory, &info) != FR_OK) _Exit(15);
        if (!info.fname[0]) break;
        if (!(info.fattrib & AM_DIR) || info.fsize != 0) _Exit(15);
        if (strcmp(info.fname, "one") == 0) names |= 1;
        if (strcmp(info.fname, "two") == 0) names |= 2;
        ++entries;
    }
    DIR extra[16];
    if (f_opendir(&directory, "/jobs/enum") != FR_LOCKED) _Exit(17);
    for (int i = 0; i < 15; ++i) if (f_opendir(&extra[i], "/jobs/enum") != FR_OK) _Exit(17);
    if (f_opendir(&extra[15], "/jobs/enum") != FR_TOO_MANY_OPEN_FILES) _Exit(17);
    for (int i = 0; i < 15; ++i) if (f_closedir(&extra[i]) != FR_OK) _Exit(17);
    if (entries != 2 || names != 3 || f_readdir(&directory, NULL) != FR_OK ||
        f_readdir(&directory, &info) != FR_OK || !info.fname[0] ||
        f_mount(NULL, "sd", 0) != FR_LOCKED || f_closedir(&directory) != FR_OK ||
        f_closedir(&directory) != FR_INVALID_OBJECT) _Exit(16);
    if (symlink("/etc/passwd", "output/card/jobs/enum/escape") ||
        f_opendir(&directory, "/jobs/enum") != FR_OK) _Exit(18);
    int denied = 0;
    for (int i = 0; i < 4; ++i) {
        FRESULT result = f_readdir(&directory, &info);
        if (result == FR_DENIED) { denied = 1; break; }
        if (result != FR_OK || !info.fname[0]) break;
    }
    if (!denied || f_closedir(&directory) != FR_OK || unlink("output/card/jobs/enum/escape")) _Exit(18);
    if (f_open(&fat_file, "/jobs/fat/via-fat.bin", FA_CREATE_NEW | FA_READ | FA_WRITE) != FR_OK ||
        f_write(&fat_file, "abc", 3, &transferred) != FR_OK || transferred != 3 || f_size(&fat_file) != 3 ||
        f_mount(NULL, "sd", 0) != FR_LOCKED || f_lseek(&fat_file, 0) != FR_OK ||
        f_read(&fat_file, bytes, 3, &transferred) != FR_OK || transferred != 3 || memcmp(bytes, "abc", 3) ||
        f_lseek(&fat_file, 2) != FR_OK || f_truncate(&fat_file) != FR_OK || f_size(&fat_file) != 2 ||
        f_close(&fat_file) != FR_OK || f_close(&fat_file) != FR_INVALID_OBJECT ||
        f_open(&fat_file, "/jobs/fat/via-fat.bin", FA_READ) != FR_OK ||
        f_write(&fat_file, "x", 1, &transferred) != FR_DENIED ||
        f_lseek(&fat_file, 100) != FR_OK || f_tell(&fat_file) != 2 || f_close(&fat_file) != FR_OK ||
        f_open(&fat_file, "/jobs/fat/via-fat.bin", FA_WRITE | FA_OPEN_APPEND) != FR_OK ||
        f_write(&fat_file, "z", 1, &transferred) != FR_OK || transferred != 1 || f_close(&fat_file) != FR_OK ||
        f_open(&fat_file, "/jobs/fat/via-fat.bin", FA_CREATE_NEW | FA_WRITE) != FR_EXIST ||
        f_unlink("/jobs/fat/via-fat.bin") != FR_OK) _Exit(19);
    FIL handles[17];
    if (f_open(&fat_file, "/jobs/fat/missing", FA_READ) != FR_NO_FILE ||
        f_open(&fat_file, "/jobs/fat/missing", FA_READ | FA_CREATE_ALWAYS) != FR_INVALID_PARAMETER ||
        symlink("/etc/passwd", "output/card/jobs/fat/open-escape") ||
        f_open(&fat_file, "/jobs/fat/open-escape", FA_READ) != FR_DENIED ||
        unlink("output/card/jobs/fat/open-escape") ||
        f_open(&fat_file, "/jobs/fat/capacity", FA_WRITE | FA_CREATE_NEW) != FR_OK ||
        f_write(&fat_file, "keep", 4, &transferred) != FR_OK || f_close(&fat_file) != FR_OK) _Exit(20);
    if (f_open(&handles[0], "/jobs/fat/capacity", FA_READ) != FR_OK ||
        f_open(&handles[1], "/jobs/fat/capacity", FA_WRITE | FA_CREATE_ALWAYS) != FR_LOCKED ||
        f_unlink("/jobs/fat/capacity") != FR_LOCKED ||
        f_rename("/jobs/fat/capacity", "/jobs/fat/other") != FR_LOCKED ||
        f_size(&handles[0]) != 4 || f_close(&handles[0]) != FR_OK ||
        f_open(&handles[0], "/jobs/fat/capacity", FA_WRITE) != FR_OK ||
        f_open(&handles[1], "/jobs/fat/capacity", FA_READ) != FR_LOCKED ||
        f_close(&handles[0]) != FR_OK) _Exit(21);
    for (int i = 0; i < 16; ++i)
        if (f_open(&handles[i], "/jobs/fat/capacity", FA_READ) != FR_OK) _Exit(20);
    if (f_open(&handles[16], "/jobs/fat/capacity", FA_WRITE | FA_CREATE_ALWAYS) != FR_TOO_MANY_OPEN_FILES) _Exit(20);
    for (int i = 0; i < 16; ++i) if (f_close(&handles[i]) != FR_OK) _Exit(20);
    if (f_open(&fat_file, "/jobs/fat/capacity", FA_READ) != FR_OK || f_size(&fat_file) != 4 ||
        f_read(&fat_file, bytes, 4, &transferred) != FR_OK || transferred != 4 || memcmp(bytes, "keep", 4) ||
        f_close(&fat_file) != FR_OK || f_unlink("/jobs/fat/capacity") != FR_OK) _Exit(20);
    errno = 0;
    if (v2_sd_fopen("/jobs/fat/missing", "r") != NULL || errno != ENOENT) _Exit(23);
    errno = 0;
    if (v2_sd_fopen("/jobs/fat/invalid", "wx") != NULL || errno != EINVAL) _Exit(23);
    if (symlink("/etc/passwd", "output/card/jobs/fat/stream-escape")) _Exit(23);
    errno = 0;
    if (v2_sd_fopen("/jobs/fat/stream-escape", "r") != NULL || errno != EACCES ||
        unlink("output/card/jobs/fat/stream-escape")) _Exit(23);
    errno = 0;
    if (v2_sd_unlink("/jobs/fat/renamed") != -1 || errno != EISDIR) _Exit(23);
    FILE *stream = v2_sd_fopen("/jobs/fat/stream", "w+");
    if (!stream) _Exit(31);
    if (fwrite("hello", 1, 5, stream) != 5) _Exit(32);
    if (fflush(stream)) _Exit(33);
    if (fseek(stream, 0, SEEK_SET)) _Exit(34);
    if (fread(bytes, 1, 5, stream) != 5 || memcmp(bytes, "hello", 5)) _Exit(35);
    if (fclose(stream)) _Exit(36);
    stream = v2_sd_fopen("/jobs/fat/stream", "a");
    if (!stream) _Exit(37);
    if (fwrite("!", 1, 1, stream) != 1 || fclose(stream)) _Exit(38);
    stream = v2_sd_fopen("/jobs/fat/stream", "r");
    if (!stream) _Exit(39);
    if (fread(bytes, 1, 6, stream) != 6 || memcmp(bytes, "hello!", 6)) _Exit(40);
    if (fclose(stream) || v2_sd_unlink("/jobs/fat/stream") != 0) _Exit(41);
    if (v2_sd_rename("/jobs/fat/renamed", "/jobs/fat/renamed2") ||
        v2_sd_remove("/jobs/fat/renamed2") || f_mkdir("/jobs/fat/renamed") != FR_OK) _Exit(24);
    errno = 0;
    if (v2_sd_remove("/jobs/fat/missing") != -1 || errno != ENOENT) _Exit(24);
    int stream_result = v2_cpp_stream_test();
    if (stream_result) { dprintf(2, "C++ stream test failed at check %d\n", stream_result); _Exit(25); }
    if (v2_sd_remove("/jobs/fat/cpp-stream")) { dprintf(2, "C++ stream cleanup failed: %d\n", errno); _Exit(25); }
    int file = open("output/card/jobs/fat/test.bin", O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (file < 0 || write(file, "abc", 3) != 3 || close(file) ||
        symlink("/etc/passwd", "output/card/jobs/fat/escape") ||
        f_stat("/jobs/fat/test.bin", &info) != FR_OK || info.fsize != 3 ||
        (info.fattrib & AM_DIR) || info.fdate == 0 ||
        f_stat("/jobs/fat/escape", &info) != FR_DENIED ||
        f_unlink("/jobs/fat/escape") != FR_DENIED || f_unlink("/jobs/fat") != FR_DENIED ||
        f_unlink("/jobs/fat/test.bin") != FR_OK || f_stat("/jobs/fat/test.bin", NULL) != FR_NO_FILE ||
        f_unlink("/jobs/fat/renamed") != FR_OK || f_unlink("/jobs/fat/renamed") != FR_NO_FILE ||
        unlink("output/card/jobs/fat/escape") || f_mount(NULL, "sd", 0) != FR_OK) _Exit(13);
    _Exit(0);
}
int main(void)
{
    if (mkdir("output/card", 0700) != 0) return 1;
    int root = open("output/card", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (root < 0 || v2_sd_volume_initialize(-1) != EBADF ||
        v2_sd_volume_initialize(root) || v2_sd_volume_initialize(root) != EALREADY || close(root)) return 3;
    if (xTaskCreate(exercise, "volume", 16384, NULL, 1, NULL) != pdPASS) return 4;
    vTaskStartScheduler();
    return 5;
}
