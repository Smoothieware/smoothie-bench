CXX ?= g++

all:
	mkdir -p output
	$(CXX) -std=c++17 -Wall -Wextra -Werror -I../lib-smoothie/host tests/bench_wire_test.cpp -o output/bench-wire-test
	output/bench-wire-test
