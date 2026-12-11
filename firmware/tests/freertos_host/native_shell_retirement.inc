// Appended only to the staged shell implementation by the test recipe.
#include <atomic>
static std::atomic<unsigned> shell_test_destroyed{0};
static std::atomic<unsigned> shell_test_writes{0};
static std::atomic<unsigned> shell_test_closes{0};
static std::atomic<unsigned> shell_test_closed_before_stream{0};
static OutputStream *shell_test_observed;
void host_shell_test_fd_clear() {}
void host_shell_test_socket_close()
{
    if (!shell_test_observed->is_closed()) ++shell_test_closed_before_stream;
    ++shell_test_closes;
}
class ShellTestStream : public OutputStream {
public:
    ShellTestStream() : OutputStream([](const char *, size_t n) -> size_t {
        ++shell_test_writes;
        return n;
    }) {}
    ~ShellTestStream() override { ++shell_test_destroyed; }
};
static void shell_retirement_test(void *)
{
    auto *shell = static_cast<shell_t *>(calloc(1, sizeof(shell_t)));
    auto *stream = new ShellTestStream;
    shell->os = stream;
    shell->magic = MAGIC;
    shells.insert(shell);
    shell_test_observed = stream;
    stream->retain_work();
    close_shell(shell);
    if (shell_test_destroyed.load() != 0) {
        printf("SHELL RETIREMENT TEST FAILED: stream destroyed before queued work\n");
        vTaskDelete(nullptr);
        return;
    }
    bool ok = shells.empty() && shell_test_closes.load() == 1 && shell_test_closed_before_stream.load() == 0;
    stream->write("x", 1);
    stream->release_work();
    ok = ok && shell_test_destroyed.load() == 1 && shell_test_writes.load() == 0;
    printf(ok ? "SHELL RETIREMENT TEST PASSED: socket closed after stream retirement\n" :
                "SHELL RETIREMENT TEST FAILED: lifetime or socket close order\n");
    vTaskDelete(nullptr);
}
void host_shell_retirement_test_start()
{
    xTaskCreate(shell_retirement_test, "shell-retirement", 4096, nullptr, 1, nullptr);
}
