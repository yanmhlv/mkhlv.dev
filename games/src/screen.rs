/// Цвет в порядке байтов ImageData: на little-endian это 0xAABBGGRR.
#[derive(Clone, Copy)]
pub struct Color(u32);

pub const fn rgb(hex: u32) -> Color {
    Color(0xff00_0000 | (hex & 0xff) << 16 | hex & 0xff00 | hex >> 16)
}

/// Спрайт строками: буква — цвет из `Paint::color`, точка прозрачна.
pub type Art = [&'static str];

/// Два цвета, которыми одинаковые спрайты отличаются друг от друга.
#[derive(Clone, Copy)]
pub struct Paint {
    pub main: Color,
    pub shade: Color,
}

impl Paint {
    fn color(self, letter: u8) -> Option<Color> {
        match letter {
            b'.' => None,
            b'A' => Some(self.main),
            b'B' => Some(self.shade),
            b'k' => Some(rgb(0x151a24)),
            b'd' => Some(rgb(0x465064)),
            b'g' => Some(rgb(0x8c98aa)),
            b'w' => Some(rgb(0xf0f2ee)),
            b'y' => Some(rgb(0xffc857)),
            b'c' => Some(rgb(0x6fe3e1)),
            b'r' => Some(rgb(0xf2545b)),
            _ => panic!("unknown sprite color {}", letter as char),
        }
    }
}

/// Поворот спрайта, нарисованного лицом вверх, или зеркало по горизонтали.
#[derive(Clone, Copy, PartialEq)]
pub enum Turn {
    None,
    Right,
    Half,
    Left,
    Mirror,
}

pub struct Screen {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}

impl Screen {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height) as usize],
        }
    }

    pub fn clear(&mut self, color: Color) {
        self.pixels.fill(color.0);
    }

    pub fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        let left = x.clamp(0, self.width);
        let right = (x + width).clamp(left, self.width);
        for row in y.max(0)..(y + height).min(self.height) {
            let start = row * self.width;
            self.pixels[(start + left) as usize..(start + right) as usize].fill(color.0);
        }
    }

    pub fn frame(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        self.rect(x, y, width, 1, color);
        self.rect(x, y + height - 1, width, 1, color);
        self.rect(x, y, 1, height, color);
        self.rect(x + width - 1, y, 1, height, color);
    }

    pub fn disc(&mut self, x: i32, y: i32, radius: i32, color: Color) {
        for dy in -radius..=radius {
            let half = ((radius * radius - dy * dy) as f32).sqrt() as i32;
            self.rect(x - half, y + dy, half * 2 + 1, 1, color);
        }
    }

    pub fn sprite(&mut self, x: i32, y: i32, art: &Art, paint: Paint, turn: Turn) {
        let last_row = art.len() as i32 - 1;
        for (row, line) in (0..).zip(art) {
            let last_column = line.len() as i32 - 1;
            for (column, letter) in (0..).zip(line.bytes()) {
                let Some(color) = paint.color(letter) else {
                    continue;
                };
                let (dx, dy) = match turn {
                    Turn::None => (column, row),
                    Turn::Right => (last_row - row, column),
                    Turn::Half => (last_column - column, last_row - row),
                    Turn::Left => (row, last_column - column),
                    Turn::Mirror => (last_column - column, row),
                };
                self.rect(x + dx, y + dy, 1, 1, color);
            }
        }
    }
}
