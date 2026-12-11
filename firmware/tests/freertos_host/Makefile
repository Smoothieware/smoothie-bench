CC ?= gcc
CFLAGS = -std=gnu11 -D_GNU_SOURCE -pthread -Iport -Ikernel/include
all:
	mkdir -p output
	$(CC) $(CFLAGS) test.c kernel/src/tasks.c kernel/src/queue.c kernel/src/list.c kernel/src/timers.c port/port.c port/utils/wait_for_event.c -o output/kernel-test
	timeout 10s output/kernel-test
