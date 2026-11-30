// Turns regular samples of a button into short presses and holds. Sampling,
// rather than edge interrupts, ignores the repeated edges of a bouncing or
// slowly rising pin.
#pragma once

#include <stdint.h>

namespace ot {

enum class PressEvent : uint8_t { None, Short, Hold };

class Press {
public:
    static constexpr int STABLE_SAMPLES = 3;        // a change must repeat this often
    static constexpr uint32_t MAX_SHORT_MS = 1500;  // between this and HOLD_MS nothing happens
    static constexpr uint32_t HOLD_MS = 3000;

    // Short on the release of a short press; Hold once, while still held.
    PressEvent sample(bool down, uint32_t now_ms) {
        if (down != down_) {
            if (++changed_ < STABLE_SAMPLES) return PressEvent::None;
            changed_ = 0;
            down_ = down;
            if (down) {
                pressed_at_ = now_ms;
                held_ = false;
                return PressEvent::None;
            }
            return !held_ && now_ms - pressed_at_ <= MAX_SHORT_MS ? PressEvent::Short : PressEvent::None;
        }
        changed_ = 0;
        if (down_ && !held_ && now_ms - pressed_at_ >= HOLD_MS) {
            held_ = true;
            return PressEvent::Hold;
        }
        return PressEvent::None;
    }

private:
    bool down_ = false;
    bool held_ = false;
    int changed_ = 0;
    uint32_t pressed_at_ = 0;
};

}  // namespace ot
