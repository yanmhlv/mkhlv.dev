/// Биты кнопок совпадают с `BUTTON` в assets/js/games.js.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Button {
    Left = 1,
    Right = 2,
    Up = 4,
    Down = 8,
    A = 16,
    B = 32,
}

#[derive(Clone, Copy)]
pub struct Pad {
    held: u32,
    pressed: u32,
}

impl Pad {
    pub fn new(held: u32, previously_held: u32) -> Self {
        Self {
            held,
            pressed: held & !previously_held,
        }
    }

    pub fn held(self, button: Button) -> bool {
        self.held & button as u32 != 0
    }

    /// Кнопку нажали именно в этом тике.
    pub fn pressed(self, button: Button) -> bool {
        self.pressed & button as u32 != 0
    }

    /// -1 влево, 1 вправо, 0 если не нажато ничего или нажато всё сразу.
    pub fn horizontal(self) -> i32 {
        i32::from(self.held(Button::Right)) - i32::from(self.held(Button::Left))
    }
}
