#!/usr/bin/env bash
# Builds the firmware and writes it to the board.
#   ./flash.sh        the application only: settings and kept data stay
#                     (once, "full" is needed for a bootloader that can roll back)
#   ./flash.sh full   bootloader, partition table (partitions.csv) and the
#                     application; needed once, when coming from the C++
#                     firmware. Settings stay (same place); kept data starts empty.
# Needs ../../rust-trial/env.sh (Rust for Xtensa, PlatformIO's ESP-IDF).
set -euo pipefail
cd "$(dirname "$0")"
. ../../rust-trial/env.sh
port=${PORT:-/dev/ttyACM0}
idf=${IDF_PATH:-$HOME/.platformio/packages/framework-espidf}
./build.sh
out=target/xtensa-esp32s3-espidf/release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/opentabula.bin "$out/opentabula"
if [ "${1:-}" = full ]; then
  python3 "$idf/components/partition_table/gen_esp32part.py" --flash-size 16MB partitions.csv target/partitions.bin
  # otadata is erased so the bootloader starts app0.
  esptool.py --chip esp32s3 --port "$port" erase_region 0xe000 0x2000
  esptool.py --chip esp32s3 --port "$port" write_flash --flash_mode dio --flash_freq 80m --flash_size 16MB \
    0x0 "$out/bootloader.bin" 0x8000 target/partitions.bin 0x10000 target/opentabula.bin
else
  # The device may be running from the second slot after an update: a blank boot
  # selector (otadata) starts the one written here.
  esptool.py --chip esp32s3 --port "$port" erase_region 0xe000 0x2000
  esptool.py --chip esp32s3 --port "$port" write_flash 0x10000 target/opentabula.bin
fi
