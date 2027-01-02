//! hotfix: робот-ремонтник бежит по крышам дата-центра и чинит баги выстрелами.
//! Сектор собирается из перемешанных отрезков и кончается ареной с маткой.

mod sector;

use crate::pad::{Button, Pad};
use crate::random::Random;
use crate::screen::{Color, Paint, Screen, Turn, rgb};
use crate::{Game, Phase, Stats};
use sector::{Marker, Sector, TILE, Tile};

const VIEW_COLUMNS: i32 = 18;
pub const WIDTH: i32 = VIEW_COLUMNS * TILE;
pub const HEIGHT: i32 = sector::ROWS as i32 * TILE;

const HEALTH: u32 = 6;
const RUN_SPEED: f32 = 1.7;
const JUMP_SPEED: f32 = 4.9;
const GRAVITY: f32 = 0.22;
const MAX_FALL: f32 = 5.0;
const HURT_TICKS: u32 = 90;
/// Прыжок срабатывает и чуть позже схода с края.
const COYOTE_TICKS: u32 = 6;
const COOLDOWN: u32 = 10;
const SPARK_SPEED: f32 = 4.6;
const QUEEN_HEALTH: u32 = 45;
const QUEEN_SIZE: f32 = 40.0;

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Area {
    fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

struct Robot {
    x: f32,
    y: f32,
    fall_speed: f32,
    looks_left: bool,
    crouches: bool,
    air_ticks: u32,
    stride: u32,
    aim: (f32, f32),
    cooldown: u32,
    hurt_ticks: u32,
    spread: bool,
    safe_x: f32,
    safe_y: f32,
}

impl Robot {
    const WIDTH: f32 = 12.0;
    const HEIGHT: f32 = 24.0;
    const CROUCH_HEIGHT: f32 = 15.0;

    fn new() -> Self {
        let (x, y) = (32.0, 100.0);
        Self {
            x,
            y,
            fall_speed: 0.0,
            looks_left: false,
            crouches: false,
            air_ticks: 0,
            stride: 0,
            aim: (1.0, 0.0),
            cooldown: 0,
            hurt_ticks: 0,
            spread: false,
            safe_x: x,
            safe_y: y,
        }
    }

    fn area(&self) -> Area {
        let height = if self.crouches {
            Self::CROUCH_HEIGHT
        } else {
            Self::HEIGHT
        };
        Area {
            x: self.x,
            y: self.y + Self::HEIGHT - height,
            width: Self::WIDTH,
            height,
        }
    }

    fn muzzle(&self) -> (f32, f32) {
        let shoulder = if self.crouches { 15.0 } else { 10.0 };
        (
            self.x + Self::WIDTH / 2.0 + self.aim.0 * 11.0,
            self.y + shoulder + self.aim.1 * 11.0,
        )
    }
}

#[derive(Clone, Copy)]
enum Species {
    /// Ползёт по платформе и разворачивается у края.
    Beetle,
    /// Летит по волне навстречу роботу.
    Moth,
    /// Сидит на месте и стреляет в робота.
    Spider,
}

struct Bug {
    species: Species,
    x: f32,
    y: f32,
    direction: f32,
    health: u32,
    age: u32,
}

impl Bug {
    const SIZE: f32 = 14.0;

    fn area(&self) -> Area {
        Area {
            x: self.x,
            y: self.y,
            width: Self::SIZE,
            height: Self::SIZE,
        }
    }

    fn reward(&self) -> u32 {
        match self.species {
            Species::Beetle => 100,
            Species::Moth => 150,
            Species::Spider => 250,
        }
    }
}

struct Queen {
    x: f32,
    y: f32,
    health: u32,
    age: u32,
}

impl Queen {
    fn area(&self) -> Area {
        Area {
            x: self.x + 4.0,
            y: self.y + 4.0,
            width: QUEEN_SIZE - 8.0,
            height: QUEEN_SIZE - 8.0,
        }
    }
}

#[derive(Clone, Copy)]
struct Spark {
    x: f32,
    y: f32,
    speed_x: f32,
    speed_y: f32,
}

impl Spark {
    fn area(self) -> Area {
        Area {
            x: self.x - 2.0,
            y: self.y - 2.0,
            width: 4.0,
            height: 4.0,
        }
    }

    fn advanced(self) -> Self {
        Self {
            x: self.x + self.speed_x,
            y: self.y + self.speed_y,
            ..self
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Gift {
    Spread,
    Repair,
}

struct Pickup {
    gift: Gift,
    x: f32,
    y: f32,
}

struct Burst {
    x: f32,
    y: f32,
    radius: i32,
    age: i32,
}

pub struct Hotfix {
    random: Random,
    sector: Sector,
    robot: Robot,
    camera: f32,
    bugs: Vec<Bug>,
    queen: Option<Queen>,
    pickups: Vec<Pickup>,
    robot_sparks: Vec<Spark>,
    bug_sparks: Vec<Spark>,
    bursts: Vec<Burst>,
    clock: u32,
    score: u32,
    health: u32,
}

impl Hotfix {
    pub fn new(mut random: Random) -> Self {
        let sector = Sector::generate(&mut random);
        let mut bugs = Vec::new();
        let mut pickups = Vec::new();
        for &(marker, column, row) in &sector.markers {
            let (x, y) = ((column * TILE) as f32, (row * TILE) as f32);
            let bug = |species, health| Bug {
                species,
                x: x + 1.0,
                y: y + 2.0,
                direction: -1.0,
                health,
                age: 0,
            };
            match marker {
                Marker::Beetle => bugs.push(bug(Species::Beetle, 2)),
                Marker::Moth => bugs.push(bug(Species::Moth, 1)),
                Marker::Spider => bugs.push(bug(Species::Spider, 4)),
                Marker::Spread => pickups.push(Pickup {
                    gift: Gift::Spread,
                    x,
                    y,
                }),
                Marker::Repair => pickups.push(Pickup {
                    gift: Gift::Repair,
                    x,
                    y,
                }),
            }
        }
        let queen = Queen {
            x: (sector.width() - 72) as f32,
            y: 50.0,
            health: QUEEN_HEALTH,
            age: 0,
        };
        Self {
            random,
            sector,
            robot: Robot::new(),
            camera: 0.0,
            bugs,
            queen: Some(queen),
            pickups,
            robot_sparks: Vec::new(),
            bug_sparks: Vec::new(),
            bursts: Vec::new(),
            clock: 0,
            score: 0,
            health: HEALTH,
        }
    }

    fn arena_start(&self) -> f32 {
        (self.sector.width() - WIDTH) as f32
    }

    fn queen_is_awake(&self) -> bool {
        self.camera >= self.arena_start()
    }

    fn blocks(&self, area: Area) -> bool {
        tiles_under(area).any(|(column, row)| self.sector.tile(column, row) == Tile::Rack)
    }

    /// Верх опоры, на которую встанет подошва, опускаясь с `from` до `to`.
    fn floor_between(&self, x: f32, width: f32, from: f32, to: f32) -> Option<f32> {
        let row = (to / TILE as f32).floor() as i32;
        let top = (row * TILE) as f32;
        let crosses = from <= top + 0.01 && to >= top;
        let columns =
            (x / TILE as f32).floor() as i32..=((x + width - 0.01) / TILE as f32).floor() as i32;
        let holds = crosses
            && columns
                .into_iter()
                .any(|column| matches!(self.sector.tile(column, row), Tile::Rack | Tile::Catwalk));
        holds.then_some(top)
    }

    fn update_robot(&mut self, pad: Pad) {
        self.aim_robot(pad);
        self.run(pad.horizontal());
        self.jump_or_fall(pad);

        let robot = &mut self.robot;
        robot.hurt_ticks = robot.hurt_ticks.saturating_sub(1);
        robot.cooldown = robot.cooldown.saturating_sub(1);
        if pad.held(Button::A) && robot.cooldown == 0 {
            robot.cooldown = COOLDOWN;
            self.shoot();
        }

        let feet = Area {
            y: self.robot.y + Robot::HEIGHT - 6.0,
            height: 6.0,
            ..self.robot.area()
        };
        let touches_cable =
            tiles_under(feet).any(|(column, row)| self.sector.tile(column, row) == Tile::Cable);
        if touches_cable {
            self.hurt();
        }
        if self.robot.y > HEIGHT as f32 + 8.0 {
            self.climb_back();
        }
    }

    fn aim_robot(&mut self, pad: Pad) {
        let robot = &mut self.robot;
        let direction = pad.horizontal();
        if direction != 0 {
            robot.looks_left = direction < 0;
        }
        robot.crouches = pad.held(Button::Down) && direction == 0 && robot.air_ticks == 0;

        let forward = if robot.looks_left { -1.0 } else { 1.0 };
        const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;
        robot.aim = match (pad.held(Button::Up), pad.held(Button::Down), direction) {
            (true, _, 0) => (0.0, -1.0),
            (true, _, _) => (forward * DIAGONAL, -DIAGONAL),
            (false, true, _) if robot.air_ticks > 0 => (forward * DIAGONAL, DIAGONAL),
            _ => (forward, 0.0),
        };
    }

    fn run(&mut self, direction: i32) {
        if direction == 0 {
            self.robot.stride = 0;
            return;
        }

        self.robot.stride += 1;
        let limit = (self.sector.width() as f32) - Robot::WIDTH;
        let x = (self.robot.x + direction as f32 * RUN_SPEED).clamp(self.camera, limit);
        let moved = Area {
            x,
            ..self.robot.area()
        };
        if !self.blocks(moved) {
            self.robot.x = x;
        }
    }

    fn jump_or_fall(&mut self, pad: Pad) {
        let robot = &mut self.robot;
        if pad.pressed(Button::B) && robot.air_ticks <= COYOTE_TICKS {
            if robot.crouches {
                // спрыгнуть сквозь мостки: подошва уходит ниже их верхнего края
                robot.y += 1.0;
                robot.crouches = false;
            } else {
                robot.fall_speed = -JUMP_SPEED;
            }
            robot.air_ticks = COYOTE_TICKS + 1;
        }
        let cut_short = robot.fall_speed < -2.0 && !pad.held(Button::B);
        if cut_short {
            robot.fall_speed = -2.0;
        }
        robot.fall_speed = (robot.fall_speed + GRAVITY).min(MAX_FALL);

        let y = self.robot.y + self.robot.fall_speed;
        if self.robot.fall_speed < 0.0 {
            let moved = Area {
                y,
                ..self.robot.area()
            };
            if self.blocks(moved) {
                self.robot.fall_speed = 0.0;
            } else {
                self.robot.y = y;
            }
            self.robot.air_ticks += 1;
            return;
        }

        let feet = self.robot.y + Robot::HEIGHT;
        match self.floor_between(self.robot.x, Robot::WIDTH, feet, y + Robot::HEIGHT) {
            Some(top) => {
                self.robot.y = top - Robot::HEIGHT;
                self.robot.fall_speed = 0.0;
                self.robot.air_ticks = 0;
                self.remember_safe_place();
            }
            // внутрь стойки снизу попасть нельзя: сбоку мешает `run`
            None => {
                self.robot.y = y;
                self.robot.air_ticks += 1;
            }
        }
    }

    fn remember_safe_place(&mut self) {
        let row = ((self.robot.y + Robot::HEIGHT) / TILE as f32) as i32;
        let column = ((self.robot.x + Robot::WIDTH / 2.0) / TILE as f32) as i32;
        let is_safe = (column - 1..=column + 1).all(|column| {
            self.sector.tile(column, row) == Tile::Rack
                && self.sector.tile(column, row - 1) == Tile::Air
        });
        if is_safe {
            self.robot.safe_x = (column * TILE) as f32 + 2.0;
            self.robot.safe_y = self.robot.y;
        }
    }

    fn climb_back(&mut self) {
        self.robot.hurt_ticks = 0;
        self.hurt();
        self.robot.x = self.robot.safe_x.max(self.camera);
        self.robot.y = self.robot.safe_y;
        self.robot.fall_speed = 0.0;
    }

    fn hurt(&mut self) {
        if self.robot.hurt_ticks > 0 {
            return;
        }
        self.robot.hurt_ticks = HURT_TICKS;
        self.robot.spread = false;
        self.health = self.health.saturating_sub(1);
        self.burst(self.robot.x + 6.0, self.robot.y + 12.0, 8);
    }

    fn shoot(&mut self) {
        let (x, y) = self.robot.muzzle();
        let (aim_x, aim_y) = self.robot.aim;
        let turns: &[f32] = if self.robot.spread {
            &[-0.22, 0.0, 0.22]
        } else {
            &[0.0]
        };
        for turn in turns {
            let (sin, cos) = turn.sin_cos();
            self.robot_sparks.push(Spark {
                x,
                y,
                speed_x: (aim_x * cos - aim_y * sin) * SPARK_SPEED,
                speed_y: (aim_x * sin + aim_y * cos) * SPARK_SPEED,
            });
        }
    }

    fn update_bugs(&mut self) {
        let right_edge = self.camera + WIDTH as f32;
        let target = (self.robot.x + 6.0, self.robot.y + 12.0);
        for bug in &mut self.bugs {
            // пока баг не показался на экране, он спит
            if bug.age == 0 && bug.x > right_edge {
                continue;
            }
            bug.age += 1;
            match bug.species {
                Species::Beetle => {
                    let x = bug.x + bug.direction * 0.6;
                    let front = if bug.direction < 0.0 {
                        x
                    } else {
                        x + Bug::SIZE
                    };
                    let column = (front / TILE as f32).floor() as i32;
                    let row = (bug.y / TILE as f32) as i32;
                    let path_is_clear = self.sector.tile(column, row) == Tile::Air
                        && matches!(
                            self.sector.tile(column, row + 1),
                            Tile::Rack | Tile::Catwalk
                        );
                    if path_is_clear {
                        bug.x = x;
                    } else {
                        bug.direction = -bug.direction;
                    }
                }
                Species::Moth => {
                    bug.x -= 1.1;
                    bug.y += (bug.age as f32 / 14.0).cos() * 1.3;
                }
                Species::Spider => {
                    if bug.age.is_multiple_of(95) {
                        let from = (bug.x + 7.0, bug.y + 5.0);
                        self.bug_sparks.push(aimed(from, target, 1.8));
                    }
                }
            }
        }
        let left_edge = self.camera - 48.0;
        self.bugs
            .retain(|bug| bug.x > left_edge && bug.y < HEIGHT as f32 + 16.0);
    }

    fn update_queen(&mut self) {
        if !self.queen_is_awake() {
            return;
        }
        let Some(queen) = &mut self.queen else {
            return;
        };

        queen.age += 1;
        queen.y = 56.0 + (queen.age as f32 / 45.0).sin() * 44.0;
        let is_angry = queen.health < QUEEN_HEALTH / 2;
        let from = (queen.x, queen.y + QUEEN_SIZE / 2.0);
        if queen.age.is_multiple_of(if is_angry { 60 } else { 90 }) {
            for slope in [-0.45, 0.0, 0.45] {
                self.bug_sparks.push(Spark {
                    x: from.0,
                    y: from.1,
                    speed_x: -2.0,
                    speed_y: slope * 2.0,
                });
            }
        }
        if queen.age.is_multiple_of(200) {
            let height = self.random.below(50) as f32;
            self.bugs.push(Bug {
                species: Species::Moth,
                x: from.0,
                y: 60.0 + height,
                direction: -1.0,
                health: 1,
                age: 1,
            });
        }
    }

    fn update_sparks(&mut self) {
        for spark in std::mem::take(&mut self.robot_sparks) {
            let spark = spark.advanced();
            if self.is_visible(spark) && !self.robot_spark_hits(spark) {
                self.robot_sparks.push(spark);
            }
        }
        for spark in std::mem::take(&mut self.bug_sparks) {
            let spark = spark.advanced();
            let hits_robot = spark.area().overlaps(self.robot.area());
            if hits_robot {
                self.hurt();
            }
            if self.is_visible(spark) && !hits_robot && !self.blocks(spark.area()) {
                self.bug_sparks.push(spark);
            }
        }
    }

    fn is_visible(&self, spark: Spark) -> bool {
        let x = spark.x - self.camera;
        (-8.0..WIDTH as f32 + 8.0).contains(&x) && (-8.0..HEIGHT as f32 + 8.0).contains(&spark.y)
    }

    fn robot_spark_hits(&mut self, spark: Spark) -> bool {
        let area = spark.area();
        if let Some(index) = self.bugs.iter().position(|bug| bug.area().overlaps(area)) {
            let bug = &mut self.bugs[index];
            bug.health -= 1;
            if bug.health == 0 {
                let bug = self.bugs.swap_remove(index);
                self.score += bug.reward();
                self.burst(bug.x + 7.0, bug.y + 7.0, 10);
            } else {
                self.burst(spark.x, spark.y, 3);
            }
            return true;
        }

        let queen_is_awake = self.queen_is_awake();
        if let Some(queen) = &mut self.queen
            && queen_is_awake
            && queen.area().overlaps(area)
        {
            queen.health -= 1;
            let is_beaten = queen.health == 0;
            self.burst(spark.x, spark.y, 4);
            if is_beaten {
                self.queen = None;
                self.score += 5000 + self.health * 500;
            }
            return true;
        }

        let blocked = self.blocks(area);
        if blocked {
            self.burst(spark.x, spark.y, 3);
        }
        blocked
    }

    fn touch(&mut self) {
        let robot = self.robot.area();
        let bug_touches = self.bugs.iter().any(|bug| bug.area().overlaps(robot));
        let queen_touches = self
            .queen
            .as_ref()
            .is_some_and(|queen| queen.area().overlaps(robot));
        if bug_touches || queen_touches {
            self.hurt();
        }

        let taken = self.pickups.iter().position(|pickup| {
            let area = Area {
                x: pickup.x,
                y: pickup.y,
                width: TILE as f32,
                height: TILE as f32,
            };
            area.overlaps(robot)
        });
        if let Some(index) = taken {
            self.score += 50;
            match self.pickups.swap_remove(index).gift {
                Gift::Spread => self.robot.spread = true,
                Gift::Repair => self.health = (self.health + 2).min(HEALTH),
            }
        }
    }

    fn follow_robot(&mut self) {
        // камера не возвращается назад, а на арене закрывает и выход
        let wanted = self.robot.x - WIDTH as f32 * 0.4;
        self.camera = wanted.clamp(self.camera, self.arena_start().max(self.camera));
    }

    fn burst(&mut self, x: f32, y: f32, radius: i32) {
        self.bursts.push(Burst {
            x,
            y,
            radius,
            age: 0,
        });
    }
}

fn tiles_under(area: Area) -> impl Iterator<Item = (i32, i32)> {
    let tile = |position: f32| (position / TILE as f32).floor() as i32;
    let columns = tile(area.x)..=tile(area.x + area.width - 0.01);
    let rows = tile(area.y)..=tile(area.y + area.height - 0.01);
    rows.flat_map(move |row| columns.clone().map(move |column| (column, row)))
}

fn aimed(from: (f32, f32), target: (f32, f32), speed: f32) -> Spark {
    let (dx, dy) = (target.0 - from.0, target.1 - from.1);
    let distance = dx.hypot(dy).max(1.0);
    Spark {
        x: from.0,
        y: from.1,
        speed_x: dx / distance * speed,
        speed_y: dy / distance * speed,
    }
}

impl Game for Hotfix {
    fn update(&mut self, pad: Pad) {
        self.clock += 1;
        for burst in &mut self.bursts {
            burst.age += 1;
        }
        self.bursts.retain(|burst| burst.age < 12);

        self.update_robot(pad);
        self.follow_robot();
        self.update_bugs();
        self.update_queen();
        self.update_sparks();
        self.touch();
    }

    fn draw(&self, screen: &mut Screen) {
        let camera = self.camera as i32;
        draw_background(screen, camera);
        self.draw_tiles(screen, camera);

        for pickup in &self.pickups {
            let bob = (self.clock / 16 % 2) as i32;
            let (color, art) = match pickup.gift {
                Gift::Spread => (rgb(0xffc857), &SPREAD),
                Gift::Repair => (rgb(0xb2f7a0), &REPAIR),
            };
            let paint = Paint {
                main: color,
                shade: rgb(0x2a2340),
            };
            let (x, y) = (pickup.x as i32 - camera + 2, pickup.y as i32 + 2 + bob);
            screen.sprite(x, y, art, paint, Turn::None);
        }
        for bug in &self.bugs {
            draw_bug(screen, bug, camera);
        }
        if let Some(queen) = &self.queen {
            self.draw_queen(screen, queen, camera);
        }
        if self.robot.hurt_ticks / 4 % 2 == 0 {
            self.draw_robot(screen, camera);
        }

        for spark in &self.robot_sparks {
            let (x, y) = (spark.x as i32 - camera, spark.y as i32);
            screen.rect(x - 2, y - 1, 4, 2, rgb(0xd9fffb));
            screen.rect(x - 1, y - 2, 2, 4, rgb(0x6fe3e1));
        }
        for spark in &self.bug_sparks {
            let (x, y) = (spark.x as i32 - camera, spark.y as i32);
            screen.disc(x, y, 2, rgb(0xf2545b));
            screen.rect(x, y, 1, 1, rgb(0xf0f2ee));
        }
        for burst in &self.bursts {
            let radius = burst.radius * (3 + burst.age) / 15;
            let (x, y) = (burst.x as i32 - camera, burst.y as i32);
            screen.disc(x, y, radius, rgb(0xffc857));
            screen.disc(x, y, radius / 2, rgb(0xf0f2ee));
        }
    }

    fn stats(&self) -> Stats {
        let queen = self.queen.as_ref().map_or(0, |queen| queen.health);
        let progress = (self.camera / self.arena_start() * 100.0) as u32;
        [self.score, self.health, progress, queen]
    }

    fn phase(&self) -> Phase {
        if self.health == 0 {
            Phase::Lost
        } else if self.queen.is_none() {
            Phase::Won
        } else {
            Phase::Playing
        }
    }
}

impl Hotfix {
    fn draw_tiles(&self, screen: &mut Screen, camera: i32) {
        let first = camera / TILE;
        for row in 0..sector::ROWS as i32 {
            for column in first..=first + VIEW_COLUMNS {
                let (x, y) = (column * TILE - camera, row * TILE);
                match self.sector.tile(column, row) {
                    Tile::Air => {}
                    Tile::Rack => {
                        let is_roof = self.sector.tile(column, row - 1) != Tile::Rack;
                        self.draw_rack(screen, x, y, column * 5 + row * 3, is_roof);
                    }
                    Tile::Catwalk => {
                        screen.rect(x, y, TILE, 3, rgb(0xe07a5f));
                        screen.rect(x, y + 3, TILE, 1, rgb(0x7a3b3f));
                        screen.rect(x + 3, y + 4, 1, 3, rgb(0x7a3b3f));
                        screen.rect(x + 11, y + 4, 1, 3, rgb(0x7a3b3f));
                    }
                    Tile::Cable => {
                        let flicker = (self.clock / 6) as i32 % 3;
                        for wire in 0..4 {
                            screen.rect(x + 1 + wire * 4, y + 9, 2, 7, rgb(0x2a2340));
                            screen.rect(x + 1 + wire * 4, y + 8, 2, 2, rgb(0xf2545b));
                        }
                        screen.rect(x + flicker * 5, y + 5, 3, 2, rgb(0xffc857));
                    }
                }
            }
        }
    }

    fn draw_rack(&self, screen: &mut Screen, x: i32, y: i32, pattern: i32, is_roof: bool) {
        screen.rect(x, y, TILE, TILE, rgb(0x34305a));
        screen.rect(x + 1, y + 6, TILE - 2, 4, rgb(0x221e40));
        screen.rect(x + 1, y + 12, TILE - 2, 3, rgb(0x221e40));
        screen.rect(x + TILE - 1, y, 1, TILE, rgb(0x1a1733));
        let is_lit = (pattern + self.clock as i32 / 30) % 4 != 0;
        let light = if pattern % 3 == 0 {
            rgb(0xffc857)
        } else {
            rgb(0x6fe3b0)
        };
        if is_lit {
            screen.rect(x + 3 + pattern % 3 * 3, y + 7, 2, 2, light);
        }
        if is_roof {
            screen.rect(x, y, TILE, 3, rgb(0x8f7fd6));
            screen.rect(x, y + 3, TILE, 1, rgb(0x55498f));
        }
    }

    fn draw_robot(&self, screen: &mut Screen, camera: i32) {
        let robot = &self.robot;
        let paint = Paint {
            main: rgb(0xf4a259),
            shade: rgb(0xa85d32),
        };
        let turn = if robot.looks_left {
            Turn::Mirror
        } else {
            Turn::None
        };
        let (x, y) = (robot.x as i32 - camera - 1, robot.y as i32);
        let legs = match (robot.air_ticks > 0, robot.stride / 6 % 2) {
            (true, _) => &LEGS_TUCKED,
            (false, 1) => &LEGS_APART,
            (false, _) => &LEGS_STRAIGHT,
        };
        if robot.crouches {
            screen.sprite(x, y + 9, &ROBOT_BODY, paint, turn);
        } else {
            screen.sprite(x, y + 17, legs, paint, turn);
            screen.sprite(x, y, &ROBOT_BODY, paint, turn);
        }

        let shoulder = if robot.crouches { 15 } else { 10 };
        let barrel = if robot.spread {
            rgb(0xffc857)
        } else {
            rgb(0xf0f2ee)
        };
        for length in 2..11 {
            let dx = (robot.aim.0 * length as f32) as i32;
            let dy = (robot.aim.1 * length as f32) as i32;
            screen.rect(x + 6 + dx, y + shoulder + dy, 3, 3, barrel);
        }
    }

    fn draw_queen(&self, screen: &mut Screen, queen: &Queen, camera: i32) {
        let (x, y) = (queen.x as i32 - camera, queen.y as i32);
        let flap = (queen.age / 5 % 2) as i32 * 5;
        for (offset, height) in [(4, 14), (15, 18), (26, 14)] {
            screen.rect(x + offset, y - 6 + flap, 9, height, rgb(0x7fb7be));
            screen.rect(x + offset + 2, y - 4 + flap, 5, height - 4, rgb(0xc9e8e6));
        }
        screen.disc(x + 26, y + 22, 13, rgb(0x5b1f47));
        screen.disc(x + 26, y + 21, 11, rgb(0xb8336a));
        for stripe in [18, 25, 32] {
            screen.rect(x + stripe, y + 13, 3, 17, rgb(0x5b1f47));
        }
        screen.disc(x + 10, y + 20, 9, rgb(0x5b1f47));
        screen.disc(x + 10, y + 20, 7, rgb(0xd95d8a));
        screen.disc(x + 6, y + 18, 3, rgb(0xffc857));
        screen.rect(x + 5, y + 17, 2, 3, rgb(0x151a24));
        screen.rect(x - 2, y + 25, 7, 2, rgb(0xf0f2ee));
        screen.rect(x + 1, y + 28, 5, 2, rgb(0xf0f2ee));

        if self.queen_is_awake() {
            let left = queen.health as i32 * 120 / QUEEN_HEALTH as i32;
            screen.rect(WIDTH / 2 - 61, 5, 122, 5, rgb(0x151a24));
            screen.rect(WIDTH / 2 - 60, 6, left, 3, rgb(0xd95d8a));
        }
    }
}

fn draw_background(screen: &mut Screen, camera: i32) {
    const SKY: [Color; 6] = [
        rgb(0x2d3a66),
        rgb(0x46487c),
        rgb(0x6d5689),
        rgb(0x9b658c),
        rgb(0xc97b84),
        rgb(0xeb9b7a),
    ];
    let band = HEIGHT / SKY.len() as i32 + 1;
    for (index, color) in (0..).zip(SKY) {
        screen.rect(0, index * band, WIDTH, band, color);
    }
    screen.disc(214, 92, 22, rgb(0xffd9a0));

    for (distance, color, width, base) in [(6, rgb(0x7b5583), 34, 60), (3, rgb(0x4d3f6f), 46, 84)] {
        let shift = camera / distance;
        for index in shift / width..=(shift + WIDTH) / width {
            let x = index * width - shift;
            let y = base + index * 37 % 41;
            screen.rect(x, y, width - 8, HEIGHT - y, color);
            // мачта с тарелкой на каждой третьей крыше
            if index % 3 == 0 {
                screen.rect(x + 9, y - 16, 2, 16, color);
                screen.disc(x + 10, y - 16, 4, color);
            }
        }
    }
}

fn draw_bug(screen: &mut Screen, bug: &Bug, camera: i32) {
    let first_frame = bug.age / 8 % 2 == 0;
    let (art, main, shade) = match (bug.species, first_frame) {
        (Species::Beetle, true) => (&BEETLE, rgb(0x59c08a), rgb(0x24634d)),
        (Species::Beetle, false) => (&BEETLE_STEP, rgb(0x59c08a), rgb(0x24634d)),
        (Species::Moth, true) => (&MOTH, rgb(0xf6d6a8), rgb(0xa8705a)),
        (Species::Moth, false) => (&MOTH_FLAP, rgb(0xf6d6a8), rgb(0xa8705a)),
        (Species::Spider, _) => (&SPIDER, rgb(0xd1495b), rgb(0x6b2038)),
    };
    let turn = if bug.direction > 0.0 {
        Turn::Mirror
    } else {
        Turn::None
    };
    let (x, y) = (bug.x as i32 - camera, bug.y as i32);
    screen.sprite(x, y, art, Paint { main, shade }, turn);
}

static ROBOT_BODY: [&str; 17] = [
    "...r..........",
    "...k..........",
    "..kkkkkkkk....",
    ".kwwwwwwwwk...",
    ".kwwkkkkkkkk..",
    ".kwwkcckcckk..",
    ".kgwkkkkkkkk..",
    "..kggggggk....",
    "...kkkkkk.....",
    ".kkAAAAAAk....",
    "kdkAAAAAAAk...",
    "kdkAAwwAAAk...",
    "kdkAAwwAABk...",
    "kdkBAAAAABk...",
    ".kkBBAAABBk...",
    "..kkBBBBkk....",
    "...kddddk.....",
];

static LEGS_STRAIGHT: [&str; 7] = [
    "...kgkkgk.....",
    "...kgkkgk.....",
    "...kgkkgk.....",
    "...kdkkdk.....",
    "...kgkkgk.....",
    "..kAAkkAAk....",
    "..kkkkkkkkk...",
];

static LEGS_APART: [&str; 7] = [
    "...kgkkgk.....",
    "..kgk..kgk....",
    "..kgk..kgk....",
    ".kdk....kdk...",
    ".kgk....kgk...",
    "kAAk....kAAk..",
    "kkkk....kkkk..",
];

static LEGS_TUCKED: [&str; 7] = [
    "...kgkkgk.....",
    "..kgkk.kgk....",
    ".kdk...kdk....",
    ".kAAk..kAAk...",
    ".kkkk..kkkk...",
    "..............",
    "..............",
];

static BEETLE: [&str; 14] = [
    "..............",
    "..............",
    ".k............",
    "..k..kkkkkk...",
    "..kkkAAkAAAk..",
    ".kBBkAAkAAAAk.",
    "kByBkAwkAAAAAk",
    "kBBBkAAkAAwAAk",
    "kBBBkAAkAAAAAk",
    ".kkkkBBkBBBBk.",
    "...kkkkkkkkk..",
    "...k..k..k....",
    "..k..k..k.....",
    "..k..k..k.....",
];

static BEETLE_STEP: [&str; 14] = [
    "..............",
    "..............",
    ".k............",
    "..k..kkkkkk...",
    "..kkkAAkAAAk..",
    ".kBBkAAkAAAAk.",
    "kByBkAwkAAAAAk",
    "kBBBkAAkAAwAAk",
    "kBBBkAAkAAAAAk",
    ".kkkkBBkBBBBk.",
    "...kkkkkkkkk..",
    "....k..k..k...",
    ".....k..k..k..",
    ".....k..k..k..",
];

static MOTH: [&str; 14] = [
    ".......kkk....",
    "......kAAAk...",
    ".....kAAAAk...",
    ".....kArAAk...",
    ".k...kAAAk....",
    "..kk.kAAk.....",
    ".kBBkkBkkkk...",
    "kByBBBBBBBBk..",
    ".kBBkkkkkkk...",
    "..kk..........",
    "..............",
    "..............",
    "..............",
    "..............",
];

static MOTH_FLAP: [&str; 14] = [
    "..............",
    "..............",
    "..............",
    "..............",
    ".k............",
    "..kk..........",
    ".kBBkkkkkkk...",
    "kByBBBBBBBBk..",
    ".kBBkkBkkkk...",
    "..kk.kAAk.....",
    ".....kAAAk....",
    ".....kArAAk...",
    "......kAAAk...",
    ".......kkk....",
];

static SPIDER: [&str; 14] = [
    "..............",
    ".kk........kk.",
    "k..k.kkkk.k..k",
    "k..kkAAAAkk..k",
    "...kAAAAAAk...",
    ".kkkAyAAyAkkk.",
    "k..kAkAAkAk..k",
    "k.kkAAAAAAkk.k",
    ".k..kBBBBk..k.",
    "k..kkBwwBkk..k",
    "k.k..kkkk..k.k",
    "k.k........k.k",
    "k.k........k.k",
    "k.k........k.k",
];

static SPREAD: [&str; 12] = [
    "kkkkkkkkkkkk",
    "kAAAAAAAAAAk",
    "kAAAAAAAABAk",
    "kAAAAAABBAAk",
    "kAAAABBAAAAk",
    "kABBBAAAAAAk",
    "kABBBBBBBBAk",
    "kAAAABBAAAAk",
    "kAAAAAABBAAk",
    "kAAAAAAAABAk",
    "kAAAAAAAAAAk",
    "kkkkkkkkkkkk",
];

static REPAIR: [&str; 12] = [
    "kkkkkkkkkkkk",
    "kAAAAAAAAAAk",
    "kAAAABBAAAAk",
    "kAAAABBAAAAk",
    "kAAAABBAAAAk",
    "kABBBBBBBBAk",
    "kABBBBBBBBAk",
    "kAAAABBAAAAk",
    "kAAAABBAAAAk",
    "kAAAABBAAAAk",
    "kAAAAAAAAAAk",
    "kkkkkkkkkkkk",
];
