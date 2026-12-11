// Appended only to the staged WebSocket implementation by the test recipe.
#include <atomic>
static std::atomic<unsigned> websocket_test_destroyed{0};
static std::atomic<unsigned> websocket_test_writes{0};
class WebSocketTestStream : public OutputStream {
public:
    WebSocketTestStream() : OutputStream([](const char *, size_t n) -> size_t {
        ++websocket_test_writes;
        return n;
    }) {}
    ~WebSocketTestStream() override { ++websocket_test_destroyed; }
};
static void websocket_retirement_test(void *)
{
    HTTPClient_t client{};
    auto *state = new WebSocketState(FREERTOS_INVALID_SOCKET, true);
    auto *stream = new WebSocketTestStream;
    state->os = stream;
    client.websocketstate = state;
    stream->retain_work();
    delete_websocket_handler(&client);
    if (websocket_test_destroyed.load() != 0) {
        printf("WEBSOCKET RETIREMENT TEST FAILED: stream destroyed before queued work\n");
        vTaskDelete(nullptr);
        return;
    }
    bool ok = client.websocketstate == nullptr;
    stream->write("x", 1);
    stream->release_work();
    ok = ok && websocket_test_destroyed.load() == 1 && websocket_test_writes.load() == 0;
    printf(ok ? "WEBSOCKET RETIREMENT TEST PASSED: queued stream survives handler deletion\n" :
                "WEBSOCKET RETIREMENT TEST FAILED: lifetime or callback mismatch\n");
    vTaskDelete(nullptr);
}
void host_websocket_retirement_test_start()
{
    xTaskCreate(websocket_retirement_test, "websocket-retirement", 4096, nullptr, 1, nullptr);
}
