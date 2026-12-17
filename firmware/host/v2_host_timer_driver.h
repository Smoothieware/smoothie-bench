#pragma once

// Start once from a running FreeRTOS task. This drives synthetic time; it does
// not claim physical interrupt latency or electrical timing fidelity.
bool v2_host_start_timer_driver();

#ifdef __cplusplus
#include <cstdlib>
#include <mutex>
#include <pthread.h>
#include <signal.h>

namespace smoothie::server {
// Holds a mutex that FreeRTOS tasks share. The POSIX port suspends a task from
// SIGALRM and runs one task at a time: a task suspended while it holds a plain
// mutex leaves the next task blocked on it, and when that task has the higher
// priority the holder never runs again and the whole firmware stops. Blocking
// the tick while the mutex is held rules that out. Keep the guarded part short
// and free of FreeRTOS calls.
class TaskLock {
public:
    explicit TaskLock(std::mutex& mutex) : mutex_(mutex)
    {
        sigset_t blocked;
        sigemptyset(&blocked);
        sigaddset(&blocked, SIGALRM);
        if (pthread_sigmask(SIG_BLOCK, &blocked, &previous_) != 0) std::abort();
        mutex_.lock();
    }
    ~TaskLock()
    {
        mutex_.unlock();
        if (pthread_sigmask(SIG_SETMASK, &previous_, nullptr) != 0) std::abort();
    }
    TaskLock(const TaskLock&) = delete;
    TaskLock& operator=(const TaskLock&) = delete;
private:
    std::mutex& mutex_;
    sigset_t previous_;
};
}
#endif
