CXX ?= g++

all:
	mkdir -p output
	$(CXX) -std=c++17 -Wall -Wextra -Werror -Isrc/storage tests/sd_sandbox_test.cpp src/storage/sd_sandbox.cpp -o output/sd-sandbox-test
	output/sd-sandbox-test
