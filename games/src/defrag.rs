//! defrag: падающие фрагменты заполняют сектора диска, полный ряд освобождается.
//! Заряд trim стирает нижний ряд, даже если в нём есть дыры.

use crate::pad::{Button, Pad};
use crate::random::Random;
use crate::screen::{Color, Screen, rgb};
use crate::{Game, Phase, Stats};

const COLUMNS: i32 = 12;
const ROWS: i32 = 18;
const CELL: i32 = 12;
const MARGIN: i32 = 6;
const PANEL: i32 = 5 * CELL;
pub const WIDTH: i32 = MARGIN * 3 + COLUMNS * CELL + PANEL;
pub const HEIGHT: i32 = MARGIN * 2 + ROWS * CELL;

const ROWS_PER_LEVEL: u32 = 8;
const ROWS_PER_TRIM: u32 = 5;
const MAX_TRIMS: u32 = 3;
const LOCK_TICKS: u32 = 26;
const ERASE_TICKS: u32 = 18;
const REPEAT_DELAY: u32 = 11;
const REPEAT_EVERY: u32 = 3;

struct Shape {
    /// Сторона квадрата, внутри которого фрагмент вращается.
    size: i32,
    cells: &'static [(i32, i32)],
    color: Color,
}

static SHAPES: [Shape; 10] = [
    Shape {
        size: 3,
        cells: &[(0, 1), (1, 1), (2, 1)],
        color: rgb(0x7bdff2),
    },
    Shape {
        size: 2,
        cells: &[(0, 0), (0, 1), (1, 1)],
        color: rgb(0xb2f7a0),
    },
    Shape {
        size: 4,
        cells: &[(0, 1), (1, 1), (2, 1), (3, 1)],
        color: rgb(0xff8fa3),
    },
    Shape {
        size: 2,
        cells: &[(0, 0), (1, 0), (0, 1), (1, 1)],
        color: rgb(0xc8b6ff),
    },
    Shape {
        size: 3,
        cells: &[(1, 0), (0, 1), (1, 1), (2, 1)],
        color: rgb(0xffa552),
    },
    Shape {
        size: 3,
        cells: &[(1, 0), (2, 0), (0, 1), (1, 1)],
        color: rgb(0x4ecdc4),
    },
    Shape {
        size: 3,
        cells: &[(0, 0), (1, 0), (1, 1), (2, 1)],
        color: rgb(0x5b8def),
    },
    Shape {
        size: 3,
        cells: &[(2, 0), (0, 1), (1, 1), (2, 1)],
        color: rgb(0xe9d985),
    },
    Shape {
        size: 3,
        cells: &[(0, 0), (0, 1), (1, 1), (2, 1)],
        color: rgb(0xd67ad2),
    },
    Shape {
        size: 3,
        cells: &[(0, 0), (2, 0), (0, 1), (1, 1), (2, 1)],
        color: rgb(0xf4f1de),
    },
];

#[derive(Clone, Copy)]
struct Fragment {
    shape: &'static Shape,
    turns: u32,
    x: i32,
    y: i32,
}

impl Fragment {
    fn entering(shape: &'static Shape) -> Self {
        Self {
            shape,
            turns: 0,
            x: (COLUMNS - shape.size) / 2,
            y: 0,
        }
    }

    fn cells(self) -> impl Iterator<Item = (i32, i32)> {
        let last = self.shape.size - 1;
        self.shape.cells.iter().map(move |&cell| {
            let (x, y) = (0..self.turns).fold(cell, |(x, y), _| (last - y, x));
            (self.x + x, self.y + y)
        })
    }

    fn moved(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    fn turned(self) -> Self {
        Self {
            turns: (self.turns + 1) % 4,
            ..self
        }
    }
}

type Row = [Option<Color>; COLUMNS as usize];

enum State {
    Falling { fall_ticks: u32, lock_ticks: u32 },
    Erasing { rows: Vec<usize>, ticks_left: u32 },
    Full,
}

impl State {
    const FALLING: Self = Self::Falling {
        fall_ticks: 0,
        lock_ticks: 0,
    };
}

pub struct Defrag {
    random: Random,
    disk: [Row; ROWS as usize],
    bag: Vec<&'static Shape>,
    fragment: Fragment,
    next: &'static Shape,
    state: State,
    held_ticks: u32,
    score: u32,
    rows: u32,
    trims: u32,
}

impl Defrag {
    pub fn new(mut random: Random) -> Self {
        let mut bag = Vec::new();
        let first = draw_shape(&mut bag, &mut random);
        let next = draw_shape(&mut bag, &mut random);
        Self {
            random,
            disk: [[None; COLUMNS as usize]; ROWS as usize],
            bag,
            fragment: Fragment::entering(first),
            next,
            state: State::FALLING,
            held_ticks: 0,
            score: 0,
            rows: 0,
            trims: 1,
        }
    }

    fn level(&self) -> u32 {
        self.rows / ROWS_PER_LEVEL + 1
    }

    fn ticks_per_row(&self) -> u32 {
        50u32.saturating_sub((self.level() - 1) * 5).max(4)
    }

    fn fits(&self, fragment: Fragment) -> bool {
        fragment.cells().all(|(x, y)| {
            (0..COLUMNS).contains(&x)
                && (0..ROWS).contains(&y)
                && self.disk[y as usize][x as usize].is_none()
        })
    }

    fn landed(&self) -> Fragment {
        let mut fragment = self.fragment;
        while self.fits(fragment.moved(0, 1)) {
            fragment = fragment.moved(0, 1);
        }
        fragment
    }

    fn slide(&mut self, pad: Pad) {
        let direction = pad.horizontal();
        if direction == 0 {
            self.held_ticks = 0;
            return;
        }

        let just_pressed = pad.pressed(Button::Left) || pad.pressed(Button::Right);
        self.held_ticks = if just_pressed { 0 } else { self.held_ticks + 1 };
        let repeats = self.held_ticks >= REPEAT_DELAY
            && (self.held_ticks - REPEAT_DELAY).is_multiple_of(REPEAT_EVERY);
        let moved = self.fragment.moved(direction, 0);
        if (just_pressed || repeats) && self.fits(moved) {
            self.fragment = moved;
        }
    }

    fn turn(&mut self) {
        let turned = self.fragment.turned();
        // у стены и на полу фрагмент сдвигается, чтобы поворот всё же получился
        let shifts = [(0, 0), (1, 0), (-1, 0), (0, -1), (2, 0), (-2, 0)];
        let fitting = shifts
            .into_iter()
            .map(|(dx, dy)| turned.moved(dx, dy))
            .find(|&candidate| self.fits(candidate));
        if let Some(fragment) = fitting {
            self.fragment = fragment;
        }
    }

    fn fall(&mut self, fall_ticks: u32, lock_ticks: u32, fast: bool) {
        let below = self.fragment.moved(0, 1);
        if !self.fits(below) {
            if lock_ticks >= LOCK_TICKS {
                self.write();
            } else {
                self.state = State::Falling {
                    fall_ticks: 0,
                    lock_ticks: lock_ticks + 1,
                };
            }
            return;
        }

        let ticks_per_row = if fast {
            self.ticks_per_row().min(3)
        } else {
            self.ticks_per_row()
        };
        let row_passed = fall_ticks + 1 >= ticks_per_row;
        if row_passed {
            self.fragment = below;
            self.score += u32::from(fast);
        }
        self.state = State::Falling {
            fall_ticks: if row_passed { 0 } else { fall_ticks + 1 },
            // накопленное ожидание не сбрасывается, иначе фрагмент можно вращать вечно
            lock_ticks,
        };
    }

    fn write(&mut self) {
        for (x, y) in self.fragment.cells() {
            self.disk[y as usize][x as usize] = Some(self.fragment.shape.color);
        }

        let full: Vec<usize> = (0..ROWS as usize)
            .filter(|&row| self.disk[row].iter().all(Option::is_some))
            .collect();
        if full.is_empty() {
            self.enter_next();
            return;
        }

        let count = full.len() as u32;
        self.score += count * count * 100 * self.level();
        let earned = (self.rows + count) / ROWS_PER_TRIM - self.rows / ROWS_PER_TRIM;
        self.trims = (self.trims + earned).min(MAX_TRIMS);
        self.rows += count;
        self.erase(full);
    }

    fn erase(&mut self, rows: Vec<usize>) {
        self.state = State::Erasing {
            rows,
            ticks_left: ERASE_TICKS,
        };
    }

    fn drop_rows(&mut self, rows: &[usize]) {
        for &row in rows {
            self.disk[..=row].rotate_right(1);
            self.disk[0] = [None; COLUMNS as usize];
        }
    }

    fn enter_next(&mut self) {
        self.fragment = Fragment::entering(self.next);
        self.next = draw_shape(&mut self.bag, &mut self.random);
        self.state = if self.fits(self.fragment) {
            State::FALLING
        } else {
            State::Full
        };
    }

    fn trim(&mut self) {
        let bottom = &mut self.disk[ROWS as usize - 1];
        if self.trims == 0 || bottom.iter().all(Option::is_none) {
            return;
        }
        self.trims -= 1;
        // ряд уходит сразу: фрагмент в воздухе продолжает падать
        self.drop_rows(&[ROWS as usize - 1]);
    }
}

/// Все фигуры выходят по разу, затем мешок перемешивается заново.
fn draw_shape(bag: &mut Vec<&'static Shape>, random: &mut Random) -> &'static Shape {
    if bag.is_empty() {
        bag.extend(&SHAPES);
        random.shuffle(bag);
    }
    bag.pop().expect("the bag was just refilled")
}

impl Game for Defrag {
    fn update(&mut self, pad: Pad) {
        match &mut self.state {
            State::Full => {}
            State::Erasing { rows, ticks_left } => {
                *ticks_left -= 1;
                if *ticks_left > 0 {
                    return;
                }
                let rows = std::mem::take(rows);
                self.drop_rows(&rows);
                self.enter_next();
            }
            State::Falling {
                fall_ticks,
                lock_ticks,
            } => {
                let (fall_ticks, lock_ticks) = (*fall_ticks, *lock_ticks);
                if pad.pressed(Button::B) {
                    self.trim();
                }
                self.slide(pad);
                if pad.pressed(Button::Up) {
                    self.turn();
                }
                if pad.pressed(Button::A) {
                    let landed = self.landed();
                    self.score += (landed.y - self.fragment.y) as u32 * 2;
                    self.fragment = landed;
                    self.write();
                    return;
                }
                self.fall(fall_ticks, lock_ticks, pad.held(Button::Down));
            }
        }
    }

    fn draw(&self, screen: &mut Screen) {
        screen.clear(rgb(0x10151d));
        screen.rect(
            MARGIN - 2,
            MARGIN - 2,
            COLUMNS * CELL + 4,
            ROWS * CELL + 4,
            rgb(0x2c3646),
        );
        for (y, row) in (0..).zip(&self.disk) {
            for (x, cell) in (0..).zip(row) {
                let (left, top) = (MARGIN + x * CELL, MARGIN + y * CELL);
                match cell {
                    Some(color) => sector(screen, left, top, *color),
                    None => {
                        screen.rect(left, top, CELL, CELL, rgb(0x10151d));
                        screen.rect(left + 5, top + 5, 2, 2, rgb(0x232c3a));
                    }
                }
            }
        }

        if let State::Erasing { rows, ticks_left } = &self.state {
            let width = COLUMNS * CELL * *ticks_left as i32 / ERASE_TICKS as i32;
            for &row in rows {
                let top = MARGIN + row as i32 * CELL;
                screen.rect(MARGIN, top, COLUMNS * CELL, CELL, rgb(0x10151d));
                screen.rect(MARGIN, top + 3, width, CELL - 6, rgb(0xb2f7a0));
            }
        } else {
            for (x, y) in self.landed().cells() {
                let (left, top) = (MARGIN + x * CELL, MARGIN + y * CELL);
                screen.frame(left + 1, top + 1, CELL - 2, CELL - 2, rgb(0x56657d));
            }
            for (x, y) in self.fragment.cells() {
                let (left, top) = (MARGIN + x * CELL, MARGIN + y * CELL);
                sector(screen, left, top, self.fragment.shape.color);
            }
        }

        let panel = MARGIN * 2 + COLUMNS * CELL;
        screen.frame(panel, MARGIN - 2, PANEL, PANEL, rgb(0x2c3646));
        let inset = (PANEL - self.next.size * CELL) / 2;
        for &(x, y) in self.next.cells {
            sector(
                screen,
                panel + inset + x * CELL,
                MARGIN - 2 + inset + y * CELL,
                self.next.color,
            );
        }
        for slot in 0..MAX_TRIMS {
            let left = panel + 4 + slot as i32 * 18;
            let top = MARGIN + PANEL + 6;
            screen.frame(left, top, 14, 14, rgb(0x2c3646));
            if slot < self.trims {
                screen.rect(left + 3, top + 3, 8, 8, rgb(0xffc857));
            }
        }
    }

    fn stats(&self) -> Stats {
        [self.score, self.rows, self.level(), self.trims]
    }

    fn phase(&self) -> Phase {
        match self.state {
            State::Full => Phase::Lost,
            State::Falling { .. } | State::Erasing { .. } => Phase::Playing,
        }
    }
}

fn sector(screen: &mut Screen, x: i32, y: i32, color: Color) {
    screen.rect(x + 1, y + 1, CELL - 2, CELL - 2, color);
    screen.rect(x + 3, y + 3, CELL - 6, 1, rgb(0x10151d));
    screen.rect(x + 3, y + 8, 3, 1, rgb(0x10151d));
}
