# Host build of the core: `make test`, `make png`, `make api`.
CORE := ../firmware/lib/core/src
LUA := ../firmware/lib/lua/src
OUT := build

SAN := -fsanitize=address,undefined -fno-sanitize-recover=all
CFLAGS := -O1 -g $(SAN) -DLUAI_MAXCCALLS=100
CXXFLAGS := -std=c++17 -Wall -Wextra $(CFLAGS) -I$(CORE) -I$(LUA)

LUA_SKIP := liolib loslib loadlib linit ldblib lcorolib
LUA_OBJ := $(patsubst $(LUA)/%.c,$(OUT)/lua/%.o,$(filter-out $(LUA_SKIP:%=$(LUA)/%.c),$(wildcard $(LUA)/*.c)))
CORE_OBJ := $(patsubst $(CORE)/%.cpp,$(OUT)/core/%.o,$(wildcard $(CORE)/*.cpp))
HEADERS := $(wildcard $(CORE)/*.h) host.h

all: test png

$(OUT)/lua/%.o: $(LUA)/%.c
	@mkdir -p $(@D)
	$(CC) $(CFLAGS) -c $< -o $@

$(OUT)/core/%.o: $(CORE)/%.cpp $(HEADERS)
	@mkdir -p $(@D)
	$(CXX) $(CXXFLAGS) -c $< -o $@

$(OUT)/%: %.cpp $(LUA_OBJ) $(CORE_OBJ) $(HEADERS)
	$(CXX) $(CXXFLAGS) $< $(CORE_OBJ) $(LUA_OBJ) -lm -o $@

test: $(OUT)/test_core $(OUT)/test_ical
	$(OUT)/test_core fixtures/open-meteo.json
	$(OUT)/test_ical

# Needs ImageMagick for the PNG step.
png: $(OUT)/render
	$< ../firmware/scripts/weather.lua $(OUT)/weather.pbm fixtures/open-meteo.json
	$< ../firmware/scripts/weather.lua $(OUT)/no-data.pbm
	$< ../firmware/scripts/weather.lua $(OUT)/stale.png fixtures/open-meteo.json Melbourne stale
	$< --settings $(OUT)/settings.pbm 192.168.1.50
	$< --settings $(OUT)/settings-offline.pbm
	$< --ap $(OUT)/access-point.png
	$< ../firmware/scripts/weather.lua $(OUT)/weather.png fixtures/open-meteo.json
	test "$$(compare -metric AE $(OUT)/weather.pbm $(OUT)/weather.png null: 2>&1)" = 0
	convert $(OUT)/settings.pbm $(OUT)/settings.png
	convert $(OUT)/settings-offline.pbm $(OUT)/settings-offline.png
	convert $(OUT)/no-data.pbm $(OUT)/no-data.png

# docs/api.md now comes from the Rust host: rust/emulator, `opentabula-emu api`.

clean:
	rm -rf $(OUT)

.PHONY: all test png clean
.SECONDARY:  # keep object files between runs
