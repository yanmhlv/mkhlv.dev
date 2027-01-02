//! Игры сайта. JS держит указатель на `Console`, раз в 1/60 с вызывает `tick`
//! и копирует готовый кадр из памяти wasm на canvas.

mod defrag;
mod hotfix;
mod pad;
mod random;
mod relay;
mod screen;

use defrag::Defrag;
use hotfix::Hotfix;
use pad::Pad;
use random::Random;
use relay::Relay;
use screen::Screen;

/// Числа читает JS: порядок совпадает с `PHASE` в assets/js/games.js.
#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
enum Phase {
    Playing = 0,
    Lost = 1,
    Won = 2,
}

/// Подписи к показателям лежат в `hud` на странице игры.
type Stats = [u32; 4];

trait Game {
    fn update(&mut self, pad: Pad);
    fn draw(&self, screen: &mut Screen);
    fn stats(&self) -> Stats;
    fn phase(&self) -> Phase;
}

pub struct Console {
    game: Box<dyn Game>,
    screen: Screen,
    held: u32,
}

impl Console {
    fn boxed(game: impl Game + 'static, width: i32, height: i32) -> Box<Self> {
        let mut screen = Screen::new(width, height);
        game.draw(&mut screen);
        Box::new(Self {
            game: Box::new(game),
            screen,
            held: 0,
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn start_defrag(seed: u32) -> Box<Console> {
    Console::boxed(
        Defrag::new(Random::new(seed)),
        defrag::WIDTH,
        defrag::HEIGHT,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn start_relay(seed: u32) -> Box<Console> {
    Console::boxed(Relay::new(Random::new(seed)), relay::WIDTH, relay::HEIGHT)
}

#[unsafe(no_mangle)]
pub extern "C" fn start_hotfix(seed: u32) -> Box<Console> {
    Console::boxed(
        Hotfix::new(Random::new(seed)),
        hotfix::WIDTH,
        hotfix::HEIGHT,
    )
}

/// Освобождает консоль: после вызова указатель недействителен.
#[unsafe(no_mangle)]
pub extern "C" fn stop(console: Box<Console>) {
    drop(console);
}

#[unsafe(no_mangle)]
pub extern "C" fn tick(console: &mut Console, held: u32) {
    if console.game.phase() != Phase::Playing {
        return;
    }

    let pad = Pad::new(held, console.held);
    console.held = held;
    console.game.update(pad);
    console.game.draw(&mut console.screen);
}

#[unsafe(no_mangle)]
pub extern "C" fn phase(console: &Console) -> u32 {
    console.game.phase() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn stat(console: &Console, index: usize) -> u32 {
    console.game.stats()[index]
}

#[unsafe(no_mangle)]
pub extern "C" fn width(console: &Console) -> i32 {
    console.screen.width
}

#[unsafe(no_mangle)]
pub extern "C" fn height(console: &Console) -> i32 {
    console.screen.height
}

/// Кадр RGBA, `width * height * 4` байт.
#[unsafe(no_mangle)]
pub extern "C" fn pixels(console: &Console) -> *const u32 {
    console.screen.pixels.as_ptr()
}
