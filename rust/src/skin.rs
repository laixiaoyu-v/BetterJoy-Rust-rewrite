//! 主界面浅色配色。
//!
//! 颜色使用 Win32 COLORREF (0x00BBGGRR)。

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub text: u32,
    pub button_background: u32,
    pub button_text: u32,
    pub border: u32,
    pub log_background: u32,
    pub log_text: u32,
}

impl Palette {
    /// 按钮按下时的填充色：浅色主题压暗，保证有可见的按压反馈。
    pub fn pressed_button_background(self) -> u32 {
        const AMOUNT: u32 = 18;
        let blend = |shift: u32| -> u32 {
            let base = (self.button_background >> shift) & 0xFF;
            (base * (100 - AMOUNT)) / 100
        };
        blend(0) | (blend(8) << 8) | (blend(16) << 16)
    }
}

/// 浅色主界面配色。
pub const LIGHT: Palette = Palette {
    background: 0x00F8_F5F3,        // #F3F5F8
    text: 0x0029_1F1A,              // #1A1F29
    button_background: 0x00FF_FFFF, // #FFFFFF
    button_text: 0x0029_1F1A,
    border: 0x00DE_D1C7, // #C7D1DE
    log_background: 0x00FF_FFFF,
    log_text: 0x0029_1F1A,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_palette_pressed_button_is_slightly_darker_than_white() {
        assert_eq!(LIGHT.button_background, 0x00FF_FFFF);
        assert_eq!(LIGHT.pressed_button_background(), 0x00D1_D1D1);
    }
}
