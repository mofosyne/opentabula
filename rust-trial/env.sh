# Source this before cargo: . ./env.sh
# Reuses PlatformIO's ESP-IDF, compiler, CMake and Ninja, so nothing else is downloaded.
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
packages="$HOME/.platformio/packages"
. "$HOME/export-esp.sh"
export IDF_PATH="$packages/framework-espidf"
export ESP_IDF_TOOLS_INSTALL_DIR=fromenv
export IDF_PYTHON_ENV_PATH="$here/.venv"
# Package versions are chosen here, not by Espressif's constraints file (not downloaded).
export IDF_PYTHON_CHECK_CONSTRAINTS=no
export ESP_ROM_ELF_DIR="$packages/tool-esp-rom-elfs/"
# The compiler package unpacks with or without an xtensa-esp-elf folder inside it,
# depending on the PlatformIO version; either is on the path.
export PATH="$here/.venv/bin:$IDF_PATH/tools:$packages/toolchain-xtensa-esp-elf/bin:$packages/toolchain-xtensa-esp-elf/xtensa-esp-elf/bin:$packages/tool-ninja:$packages/tool-cmake/bin:$PATH"
