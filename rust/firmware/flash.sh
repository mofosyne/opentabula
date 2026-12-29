#!/usr/bin/env bash
# Builds the firmware and writes it to the board.
#   ./flash.sh        the application only: settings and kept data stay
#                     (once, "full" is needed for a bootloader that can roll back)
#   ./flash.sh full   bootloader, partition table (partitions.csv) and the
#                     application. Settings and kept data stay if the board
#                     already has this partition table.
#   ./flash.sh erase  erases the whole flash first: needed once, when coming
#                     from the C++ firmware or a table before 2026-12-29.
#                     Everything saved on the device is lost.
# Needs ../esp/env.sh (Rust for Xtensa, PlatformIO's ESP-IDF).
set -euo pipefail
case "${1:-}" in ''|full|erase) ;; *) echo "usage: $0 [full|erase]" >&2; exit 2 ;; esac
cd "$(dirname "$0")"
. ../esp/env.sh
port=${PORT:-/dev/ttyACM0}
idf=${IDF_PATH:-$HOME/.platformio/packages/framework-espidf}
./build.sh
# On battery the device may be asleep, and asleep it has no USB port. Woken, it stays awake
# while a computer is connected.
if [ ! -e "$port" ]; then
  echo "No $port: the device may be asleep. Press its middle button to wake it (waiting 60 s)."
  for _ in $(seq 60); do [ -e "$port" ] && break; sleep 1; done
  [ -e "$port" ] || { echo "Still no $port. Or hold BOOT, tap RESET, release BOOT for download mode." >&2; exit 1; }
  sleep 2 # let the console start
fi
# Readings the device holds in memory are lost by the reset that flashing causes: ask it
# to write them first. Best effort: a sleeping device has no console, and says nothing.
if [ -e "$port" ]; then
  python3 - "$port" <<'PY' || true
import os, sys, termios, time
fd = os.open(sys.argv[1], os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
attrs = termios.tcgetattr(fd)
attrs[3] &= ~(termios.ECHO | termios.ICANON)
termios.tcsetattr(fd, termios.TCSANOW, attrs)
os.write(fd, b"sensors save\n")
out, start = b"", time.time()
while time.time() - start < 3 and b"written" not in out:
    try:
        out += os.read(fd, 4096)
    except BlockingIOError:
        time.sleep(0.1)
line = next((l for l in out.decode(errors="replace").splitlines() if "written" in l), None)
print(line.strip() if line else "sensors: the device did not answer; readings it held may be lost")
PY
fi
out=target/xtensa-esp32s3-espidf/release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/opentabula.bin "$out/opentabula"
if [ "${1:-}" = erase ]; then
  esptool.py --chip esp32s3 --port "$port" erase_flash
fi
if [ -n "${1:-}" ]; then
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
