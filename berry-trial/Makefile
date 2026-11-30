# PC build of Berry plus the trial binding, as a static library for the Rust host.
BERRY := .tools/berry
GEN   := build/generate
OUT   := build/pc
SRCS  := $(wildcard $(BERRY)/src/*.c) $(BERRY)/default/be_modtab.c port/ot_port.c port/ot_berry.c
OBJS  := $(patsubst %.c,$(OUT)/%.o,$(notdir $(SRCS)))
CFLAGS := -std=c99 -D_DEFAULT_SOURCE -O2 -Iport -I$(BERRY)/src -I$(GEN) -w

vpath %.c $(BERRY)/src $(BERRY)/default port

$(OUT)/libberry_host.a: $(OBJS)
	ar rcs $@ $^

$(OUT)/%.o: %.c port/berry_conf.h | $(GEN)/be_const_strtab.h
	@mkdir -p $(OUT)
	$(CC) $(CFLAGS) -c $< -o $@

$(GEN)/be_const_strtab.h: port/berry_conf.h
	@mkdir -p $(GEN)
	python3 $(BERRY)/tools/coc/coc -o $(GEN) $(BERRY)/src $(BERRY)/default -c port/berry_conf.h

clean:
	rm -rf build
