// Pin map from the Seeed driver board schematic v1.0 (see docs/CONTEXT.md).
#pragma once

namespace board {

constexpr int EPD_SCK = 7;
constexpr int EPD_MOSI = 9;
constexpr int EPD_CS = 44;
constexpr int EPD_DC = 10;
constexpr int EPD_RST = 38;
constexpr int EPD_BUSY = 4;
constexpr int PWR_EN = 43;  // high = VCC_3V3 on (panel, external flash)

constexpr int BUTTONS[3] = {2, 3, 5};  // active low, external pull-ups

constexpr int BAT_ADC = 1;
constexpr int ADC_EN = 6;  // high = battery divider powered

constexpr int FLASH_SCK = 13;
constexpr int FLASH_MOSI = 11;
constexpr int FLASH_MISO = 12;
constexpr int FLASH_CS = 40;

}  // namespace board
