CXX ?= c++

.PHONY: test
test:
	mkdir -p output
	$(CXX) -std=c++17 -Wall -Wextra -Werror -I../lib-smoothie/host -I../lib-smoothie/include tests/thermal_model_test.cpp ../lib-smoothie/src/models/thermal_model.cpp -o output/thermal-model-test
	./output/thermal-model-test
