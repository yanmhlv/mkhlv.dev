//! relay: ровер на гусеницах защищает вышку связи в центре карты.
//! Дроны приходят волнами с краёв, каждая волна — на новой карте.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::pad::{Button, Pad};
use crate::random::Random;
use crate::screen::{Paint, Screen, Turn, rgb};
use crate::{Game, Phase, Stats};

const TILE_COLUMNS: usize = 17;
const TILE_ROWS: usize = 13;
/// Ландшафт хранится четвертями тайла, чтобы стены крошились по частям.
const COLUMNS: usize = TILE_COLUMNS * 2;
const ROWS: usize = TILE_ROWS * 2;
const CELL: i32 = 8;
const BODY: i32 = CELL * 2;
pub const WIDTH: i32 = COLUMNS as i32 * CELL;
pub const HEIGHT: i32 = ROWS as i32 * CELL;

const TOWER_TILE: (usize, usize) = (TILE_COLUMNS / 2, TILE_ROWS / 2);
const HOME: (i32, i32) = (TOWER_TILE.0 as i32 * BODY, (TOWER_TILE.1 as i32 + 1) * BODY);
const GATES: [(usize, usize); 6] = [
    (0, 0),
    (TILE_COLUMNS - 1, 0),
    (0, TILE_ROWS - 1),
    (TILE_COLUMNS - 1, TILE_ROWS - 1),
    (0, TILE_ROWS / 2),
    (TILE_COLUMNS - 1, TILE_ROWS / 2),
];

const TOWER_HEALTH: u32 = 8;
/// Дальше этого числа клеток дрон по вышке не стреляет: игрок успевает вмешаться.
const TOWER_RANGE: i32 = 6;
const LIVES: u32 = 3;
const START_BAGS: u32 = 3;
const MAX_BAGS: u32 = 6;
const SHIELD_TICKS: u32 = 150;
const RESPAWN_TICKS: u32 = 60;
const BREAK_TICKS: u32 = 110;
const PLAYER_SHOTS: usize = 2;
const PLAYER_COOLDOWN: u32 = 14;
const SHOT_SPEED: i32 = 3;

#[derive(Clone, Copy, PartialEq)]
enum Ground {
    Sand,
    Hedge,
    Bags,
    Rock,
    Water,
    Tower,
}

impl Ground {
    fn stops_rover(self) -> bool {
        self != Self::Sand
    }

    fn stops_shot(self) -> bool {
        !matches!(self, Self::Sand | Self::Water)
    }

    fn breaks(self) -> bool {
        matches!(self, Self::Hedge | Self::Bags)
    }
}

type Tiles = [[Ground; TILE_COLUMNS]; TILE_ROWS];
type Map = [[Ground; COLUMNS]; ROWS];

#[derive(Clone, Copy, PartialEq)]
enum Facing {
    Up,
    Right,
    Down,
    Left,
}

impl Facing {
    const ALL: [Self; 4] = [Self::Up, Self::Right, Self::Down, Self::Left];

    fn step(self) -> (i32, i32) {
        match self {
            Self::Up => (0, -1),
            Self::Right => (1, 0),
            Self::Down => (0, 1),
            Self::Left => (-1, 0),
        }
    }

    fn is_vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }

    fn turn(self) -> Turn {
        match self {
            Self::Up => Turn::None,
            Self::Right => Turn::Right,
            Self::Down => Turn::Half,
            Self::Left => Turn::Left,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Body {
    x: i32,
    y: i32,
    facing: Facing,
}

impl Body {
    fn overlaps(self, other: Self) -> bool {
        (self.x - other.x).abs() < BODY && (self.y - other.y).abs() < BODY
    }

    fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + BODY).contains(&x) && (self.y..self.y + BODY).contains(&y)
    }

    fn center(self) -> (i32, i32) {
        (self.x + BODY / 2, self.y + BODY / 2)
    }

    /// Поворачивает и при смене оси выравнивает по сетке, чтобы проходить в проёмы.
    fn faced(self, facing: Facing) -> Self {
        if facing.is_vertical() == self.facing.is_vertical() {
            return Self { facing, ..self };
        }
        let align = |position: i32| (position + CELL / 2) / CELL * CELL;
        Self {
            x: align(self.x),
            y: align(self.y),
            facing,
        }
    }

    fn advanced(self) -> Self {
        let (dx, dy) = self.facing.step();
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    fn cell(self) -> Option<(usize, usize)> {
        let aligned = self.x % CELL == 0 && self.y % CELL == 0;
        aligned.then_some(((self.x / CELL) as usize, (self.y / CELL) as usize))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Model {
    /// Быстрый, гонится за игроком.
    Scout,
    /// Обычный, идёт к вышке.
    Digger,
    /// Медленный, выдерживает три попадания.
    Crusher,
}

impl Model {
    fn health(self) -> u32 {
        match self {
            Self::Scout | Self::Digger => 1,
            Self::Crusher => 3,
        }
    }

    /// Четвертей пикселя за тик.
    fn speed(self) -> i32 {
        match self {
            Self::Scout => 4,
            Self::Digger => 2,
            Self::Crusher => 1,
        }
    }

    fn reward(self) -> u32 {
        match self {
            Self::Scout => 150,
            Self::Digger => 100,
            Self::Crusher => 300,
        }
    }

    fn paint(self) -> Paint {
        match self {
            Self::Scout => Paint {
                main: rgb(0xf26fa5),
                shade: rgb(0x9c3868),
            },
            Self::Digger => Paint {
                main: rgb(0xf08a4b),
                shade: rgb(0x9a4a23),
            },
            Self::Crusher => Paint {
                main: rgb(0x9b7ede),
                shade: rgb(0x56408c),
            },
        }
    }
}

struct Drone {
    model: Model,
    body: Body,
    health: u32,
    quarters: i32,
    cooldown: u32,
}

enum Player {
    Driving {
        body: Body,
        shield: u32,
        cooldown: u32,
    },
    Wrecked {
        ticks_left: u32,
    },
}

impl Player {
    const fn at_home() -> Self {
        Self::Driving {
            body: Body {
                x: HOME.0,
                y: HOME.1,
                facing: Facing::Up,
            },
            shield: SHIELD_TICKS,
            cooldown: 0,
        }
    }

    fn body(&self) -> Option<Body> {
        match self {
            Self::Driving { body, .. } => Some(*body),
            Self::Wrecked { .. } => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Player,
    Drones,
}

#[derive(Clone, Copy)]
struct Shot {
    side: Side,
    x: i32,
    y: i32,
    facing: Facing,
}

impl Shot {
    fn from(body: Body, side: Side) -> Self {
        let (x, y) = body.center();
        let (dx, dy) = body.facing.step();
        Self {
            side,
            x: x + dx * BODY / 2,
            y: y + dy * BODY / 2,
            facing: body.facing,
        }
    }

    /// Точки по краям снаряда: он шириной в проём и задевает обе четверти тайла.
    fn edges(self) -> [(i32, i32); 2] {
        if self.facing.is_vertical() {
            [(self.x - 3, self.y), (self.x + 2, self.y)]
        } else {
            [(self.x, self.y - 3), (self.x, self.y + 2)]
        }
    }
}

struct Blast {
    x: i32,
    y: i32,
    radius: i32,
    age: i32,
}

pub struct Relay {
    random: Random,
    map: Map,
    player: Player,
    drones: Vec<Drone>,
    shots: Vec<Shot>,
    blasts: Vec<Blast>,
    waiting: Vec<Model>,
    spawn_ticks: u32,
    /// Пауза перед следующей волной; отсчёт идёт, когда дронов не осталось.
    break_ticks: u32,
    tower_health: u32,
    tower_costs: Costs,
    player_costs: Costs,
    clock: u32,
    score: u32,
    lives: u32,
    wave: u32,
    bags: u32,
}

impl Relay {
    pub fn new(mut random: Random) -> Self {
        let map = generate_map(&mut random);
        let mut relay = Self {
            random,
            map,
            player: Player::at_home(),
            drones: Vec::new(),
            shots: Vec::new(),
            blasts: Vec::new(),
            waiting: Vec::new(),
            spawn_ticks: 60,
            break_ticks: BREAK_TICKS,
            tower_health: TOWER_HEALTH,
            tower_costs: UNREACHABLE,
            player_costs: UNREACHABLE,
            clock: 0,
            score: 0,
            lives: LIVES,
            wave: 1,
            bags: START_BAGS,
        };
        relay.waiting = relay.wave_models();
        relay
    }

    fn wave_models(&mut self) -> Vec<Model> {
        let count = (3 + self.wave * 2).min(20) as usize;
        let crushers = (self.wave as usize / 2).min(count / 3);
        let scouts = (self.wave as usize).min(count / 3);
        let mut models = vec![Model::Digger; count];
        models[..crushers].fill(Model::Crusher);
        models[crushers..crushers + scouts].fill(Model::Scout);
        self.random.shuffle(&mut models);
        models
    }

    fn start_wave(&mut self) {
        self.wave += 1;
        self.score += 500;
        self.tower_health = (self.tower_health + 1).min(TOWER_HEALTH);
        self.bags = (self.bags + 2).min(MAX_BAGS);
        self.map = generate_map(&mut self.random);
        self.shots.clear();
        self.blasts.clear();
        self.player = Player::at_home();
        self.break_ticks = BREAK_TICKS;
        self.spawn_ticks = 60;
        self.waiting = self.wave_models();
    }

    fn cell_at(&self, x: i32, y: i32) -> Option<Ground> {
        let inside = (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y);
        inside.then(|| self.map[(y / CELL) as usize][(x / CELL) as usize])
    }

    fn ground_is_free(&self, body: Body) -> bool {
        let last = BODY - 1;
        [(0, 0), (last, 0), (0, last), (last, last)]
            .into_iter()
            .all(|(dx, dy)| {
                self.cell_at(body.x + dx, body.y + dy)
                    .is_some_and(|ground| !ground.stops_rover())
            })
    }

    fn others<'a>(&'a self, body: Body) -> impl Iterator<Item = Body> + 'a {
        self.drones
            .iter()
            .map(|drone| drone.body)
            .chain(self.player.body())
            .filter(move |&other| other != body)
    }

    /// Разъехаться можно всегда: запрещён только шаг, который создаёт наезд.
    fn can_move(&self, from: Body, to: Body) -> bool {
        self.ground_is_free(to)
            && self
                .others(from)
                .all(|other| !to.overlaps(other) || from.overlaps(other))
    }

    fn update_player(&mut self, pad: Pad) {
        let Player::Driving {
            body,
            shield,
            cooldown,
        } = self.player
        else {
            self.wait_for_respawn();
            return;
        };

        let wanted = [
            (Button::Up, Facing::Up),
            (Button::Right, Facing::Right),
            (Button::Down, Facing::Down),
            (Button::Left, Facing::Left),
        ];
        let newest = wanted.iter().find(|(button, _)| pad.pressed(*button));
        let still_held = wanted
            .iter()
            .find(|(button, facing)| *facing == body.facing && pad.held(*button));
        let any_held = wanted.iter().find(|(button, _)| pad.held(*button));

        let mut moved = body;
        if let Some(&(_, facing)) = newest.or(still_held).or(any_held) {
            let faced = body.faced(facing);
            moved = if self.can_move(body, faced) {
                faced
            } else {
                Body { facing, ..body }
            };
            let ahead = moved.advanced();
            if self.can_move(body, ahead) {
                moved = ahead;
            }
        }

        let loaded = cooldown == 0;
        let own_shots = self
            .shots
            .iter()
            .filter(|shot| shot.side == Side::Player)
            .count();
        let fires = pad.held(Button::A) && loaded && own_shots < PLAYER_SHOTS;
        if fires {
            self.shots.push(Shot::from(moved, Side::Player));
        }
        self.player = Player::Driving {
            body: moved,
            shield: shield.saturating_sub(1),
            cooldown: if fires {
                PLAYER_COOLDOWN
            } else {
                cooldown.saturating_sub(1)
            },
        };
        if pad.pressed(Button::B) {
            self.place_bags(moved);
        }
    }

    fn wait_for_respawn(&mut self) {
        let Player::Wrecked { ticks_left } = &mut self.player else {
            return;
        };
        *ticks_left = ticks_left.saturating_sub(1);
        if *ticks_left > 0 || self.lives == 0 {
            return;
        }
        self.player = Player::at_home();
        // мешки, поставленные на точке возврата, заперли бы ровер
        let (column, row) = ((HOME.0 / CELL) as usize, (HOME.1 / CELL) as usize);
        for line in &mut self.map[row..row + 2] {
            line[column..column + 2].fill(Ground::Sand);
        }
    }

    /// Мешки ложатся вплотную за кормой, по сетке.
    fn place_bags(&mut self, body: Body) {
        let (dx, dy) = body.facing.step();
        let behind = |position: i32, step: i32| match step {
            1 => (position - BODY).div_euclid(CELL) * CELL,
            -1 => (position + BODY + CELL - 1) / CELL * CELL,
            _ => (position + CELL / 2) / CELL * CELL,
        };
        let place = Body {
            x: behind(body.x, dx),
            y: behind(body.y, dy),
            facing: body.facing,
        };
        let occupied = self.others(body).any(|other| other.overlaps(place));
        if self.bags == 0 || occupied || !self.ground_is_free(place) {
            return;
        }

        self.bags -= 1;
        let (column, row) = ((place.x / CELL) as usize, (place.y / CELL) as usize);
        for line in &mut self.map[row..row + 2] {
            line[column..column + 2].fill(Ground::Bags);
        }
    }

    fn spawn_drones(&mut self) {
        self.spawn_ticks = self.spawn_ticks.saturating_sub(1);
        let crowd = (3 + self.wave as usize / 2).min(7);
        if self.spawn_ticks > 0 || self.drones.len() >= crowd {
            return;
        }
        let Some(&model) = self.waiting.last() else {
            return;
        };

        let (column, row) = GATES[self.random.below(GATES.len())];
        let body = Body {
            x: column as i32 * BODY,
            y: row as i32 * BODY,
            facing: if column == 0 {
                Facing::Right
            } else {
                Facing::Left
            },
        };
        if !self.ground_is_free(body) || self.others(body).any(|other| other.overlaps(body)) {
            return;
        }
        self.waiting.pop();
        self.spawn_ticks = 150u32.saturating_sub(self.wave * 10).max(50);
        self.drones.push(Drone {
            model,
            body,
            health: model.health(),
            quarters: 0,
            cooldown: 40,
        });
    }

    fn update_drone(&mut self, index: usize) {
        let drone = &self.drones[index];
        let model = drone.model;
        let mut body = drone.body;
        let mut quarters = drone.quarters + model.speed();

        while quarters >= 4 {
            quarters -= 4;
            if let Some(cell) = body.cell() {
                body.facing = self.choose_facing(model, body, cell);
            }
            let ahead = body.advanced();
            if self.can_move(self.drones[index].body, ahead) {
                body = ahead;
            }
            self.drones[index].body = body;
        }

        let cooldown = self.drones[index].cooldown.saturating_sub(1);
        let fires = cooldown == 0 && (self.sees_target(body) || self.random.one_in(90));
        if fires {
            self.shots.push(Shot::from(body, Side::Drones));
        }
        let drone = &mut self.drones[index];
        drone.quarters = quarters;
        drone.cooldown = if fires {
            100u32.saturating_sub(self.wave * 5).max(50)
        } else {
            cooldown
        };
    }

    fn choose_facing(&mut self, model: Model, body: Body, cell: (usize, usize)) -> Facing {
        let blocked = !self.can_move(body, body.advanced());
        let wanders = self.random.one_in(if blocked { 40 } else { 12 });
        if wanders {
            return Facing::ALL[self.random.below(4)];
        }

        let costs = match model {
            Model::Scout => &self.player_costs,
            Model::Digger | Model::Crusher => &self.tower_costs,
        };
        Facing::ALL
            .into_iter()
            .filter_map(|facing| {
                let (column, row) = neighbour(cell, facing)?;
                Some((costs[row][column], facing != body.facing, facing))
            })
            .min_by_key(|&(cost, turns, _)| (cost, turns))
            .map_or(body.facing, |(_, _, facing)| facing)
    }

    /// Впереди по прямой игрок, вышка или то, что можно разрушить вплотную.
    fn sees_target(&self, body: Body) -> bool {
        let (mut x, mut y) = body.center();
        let (dx, dy) = body.facing.step();
        for distance in 1.. {
            x += dx * CELL;
            y += dy * CELL;
            if self
                .player
                .body()
                .is_some_and(|player| player.contains(x, y))
            {
                return true;
            }
            match self.cell_at(x, y) {
                None | Some(Ground::Rock) => return false,
                Some(Ground::Tower) => return distance <= TOWER_RANGE,
                Some(Ground::Hedge | Ground::Bags) => return distance <= 2,
                Some(Ground::Sand | Ground::Water) => {}
            }
        }
        false
    }

    fn update_shots(&mut self) {
        for mut shot in std::mem::take(&mut self.shots) {
            let (dx, dy) = shot.facing.step();
            let mut flying = true;
            for _ in 0..SHOT_SPEED {
                shot.x += dx;
                shot.y += dy;
                flying = !self.hit(shot);
                if !flying {
                    break;
                }
            }
            if flying {
                self.shots.push(shot);
            }
        }
        self.cancel_crossing_shots();
    }

    fn cancel_crossing_shots(&mut self) {
        let shots = self.shots.clone();
        self.shots.retain(|shot| {
            !shots.iter().any(|other| {
                other.side != shot.side
                    && (other.x - shot.x).abs() < 5
                    && (other.y - shot.y).abs() < 5
            })
        });
    }

    /// Применяет попадание и сообщает, остановился ли снаряд.
    fn hit(&mut self, shot: Shot) -> bool {
        self.hit_ground(shot)
            || match shot.side {
                Side::Player => self.hit_drone(shot),
                Side::Drones => self.hit_player(shot),
            }
    }

    fn hit_ground(&mut self, shot: Shot) -> bool {
        let mut stopped = false;
        let mut hits_tower = false;
        for (x, y) in shot.edges() {
            let Some(ground) = self.cell_at(x, y) else {
                stopped = true;
                continue;
            };
            stopped |= ground.stops_shot();
            hits_tower |= ground == Ground::Tower;
            if ground.breaks() {
                self.map[(y / CELL) as usize][(x / CELL) as usize] = Ground::Sand;
            }
        }

        if hits_tower && shot.side == Side::Drones {
            self.tower_health = self.tower_health.saturating_sub(1);
            self.explode(shot.x, shot.y, 10);
        } else if stopped {
            self.explode(shot.x, shot.y, 4);
        }
        stopped
    }

    fn hit_drone(&mut self, shot: Shot) -> bool {
        let Some(index) = self
            .drones
            .iter()
            .position(|drone| drone.body.contains(shot.x, shot.y))
        else {
            return false;
        };

        let drone = &mut self.drones[index];
        drone.health -= 1;
        if drone.health > 0 {
            self.explode(shot.x, shot.y, 4);
            return true;
        }
        let drone = self.drones.swap_remove(index);
        let (x, y) = drone.body.center();
        self.score += drone.model.reward();
        self.explode(x, y, 12);
        true
    }

    fn hit_player(&mut self, shot: Shot) -> bool {
        let Player::Driving { body, shield, .. } = self.player else {
            return false;
        };
        if !body.contains(shot.x, shot.y) {
            return false;
        }
        if shield > 0 {
            self.explode(shot.x, shot.y, 4);
            return true;
        }

        let (x, y) = body.center();
        self.explode(x, y, 14);
        self.lives -= 1;
        self.player = Player::Wrecked {
            ticks_left: RESPAWN_TICKS,
        };
        true
    }

    fn explode(&mut self, x: i32, y: i32, radius: i32) {
        self.blasts.push(Blast {
            x,
            y,
            radius,
            age: 0,
        });
    }
}

type Costs = [[u32; COLUMNS]; ROWS];
const UNREACHABLE: Costs = [[u32::MAX; COLUMNS]; ROWS];

fn neighbour((column, row): (usize, usize), facing: Facing) -> Option<(usize, usize)> {
    let (dx, dy) = facing.step();
    let column = column.checked_add_signed(dx as isize)?;
    let row = row.checked_add_signed(dy as isize)?;
    // ровер занимает 2×2 клетки, поэтому последний ряд и столбец ему недоступны
    (column < COLUMNS - 1 && row < ROWS - 1).then_some((column, row))
}

/// Стоимость пути ровера 2×2 до цели; разрушаемое дороже открытого.
fn costs_to(map: &Map, goal: (usize, usize), goal_is_tower: bool) -> Costs {
    let entry_cost = |(column, row): (usize, usize)| {
        let mut cost = 1;
        for ground in map[row..row + 2]
            .iter()
            .flat_map(|line| &line[column..column + 2])
        {
            match ground {
                Ground::Sand => {}
                Ground::Hedge | Ground::Bags => cost = 7,
                Ground::Tower if goal_is_tower => {}
                Ground::Tower | Ground::Rock | Ground::Water => return None,
            }
        }
        Some(cost)
    };

    let mut costs = UNREACHABLE;
    costs[goal.1][goal.0] = 0;
    let mut queue = BinaryHeap::from([Reverse((0, goal))]);
    while let Some(Reverse((cost, cell))) = queue.pop() {
        for next in Facing::ALL
            .into_iter()
            .filter_map(|facing| neighbour(cell, facing))
        {
            let Some(entry) = entry_cost(next) else {
                continue;
            };
            let total = cost + entry;
            if total < costs[next.1][next.0] {
                costs[next.1][next.0] = total;
                queue.push(Reverse((total, next)));
            }
        }
    }
    costs
}

/// Карта симметрична по обеим осям; негодные, где вышка отрезана, отбрасываются.
fn generate_map(random: &mut Random) -> Map {
    loop {
        let map = expand(&generate_tiles(random));
        let tower = (TOWER_TILE.0 * 2, TOWER_TILE.1 * 2);
        let costs = costs_to(&map, tower, true);
        let gates_are_connected = GATES
            .iter()
            .all(|&(column, row)| costs[row * 2][column * 2] != u32::MAX);
        if gates_are_connected {
            return map;
        }
    }
}

fn generate_tiles(random: &mut Random) -> Tiles {
    let mut tiles = [[Ground::Sand; TILE_COLUMNS]; TILE_ROWS];
    for row in 0..=TILE_ROWS / 2 {
        for column in 0..=TILE_COLUMNS / 2 {
            let ground = match random.below(20) {
                0..8 => Ground::Hedge,
                8..10 => Ground::Rock,
                10 => Ground::Water,
                _ => Ground::Sand,
            };
            for y in [row, TILE_ROWS - 1 - row] {
                for x in [column, TILE_COLUMNS - 1 - column] {
                    tiles[y][x] = ground;
                }
            }
        }
    }

    for (column, row) in GATES {
        tiles[row][column] = Ground::Sand;
    }
    // двор вокруг вышки пуст, живая изгородь прикрывает его по углам
    let (tower_column, tower_row) = TOWER_TILE;
    for line in &mut tiles[tower_row - 1..=tower_row + 1] {
        line[tower_column - 1..=tower_column + 1].fill(Ground::Sand);
    }
    for row in [tower_row - 2, tower_row + 2] {
        for column in [tower_column - 2, tower_column + 2] {
            tiles[row][column] = Ground::Hedge;
        }
    }
    tiles[tower_row][tower_column] = Ground::Tower;
    tiles
}

fn expand(tiles: &Tiles) -> Map {
    std::array::from_fn(|row| std::array::from_fn(|column| tiles[row / 2][column / 2]))
}

impl Game for Relay {
    fn update(&mut self, pad: Pad) {
        self.clock += 1;
        for blast in &mut self.blasts {
            blast.age += 1;
        }
        self.blasts.retain(|blast| blast.age < 14);

        if self.clock % 20 == 1 {
            let tower = (TOWER_TILE.0 * 2, TOWER_TILE.1 * 2);
            self.tower_costs = costs_to(&self.map, tower, true);
            let player = self.player.body().map_or(HOME, |body| (body.x, body.y));
            let cell = ((player.0 / CELL) as usize, (player.1 / CELL) as usize);
            self.player_costs = costs_to(&self.map, cell, false);
        }

        self.update_player(pad);
        self.spawn_drones();
        for index in 0..self.drones.len() {
            self.update_drone(index);
        }
        self.update_shots();

        if self.waiting.is_empty() && self.drones.is_empty() {
            self.break_ticks -= 1;
            if self.break_ticks == 0 {
                self.start_wave();
            }
        }
    }

    fn draw(&self, screen: &mut Screen) {
        screen.clear(rgb(0x2b4141));
        for (row, line) in (0..).zip(&self.map) {
            for (column, ground) in (0..).zip(line) {
                draw_ground(screen, column, row, *ground, self.clock);
            }
        }
        self.draw_tower(screen);

        for drone in &self.drones {
            let art = match drone.model {
                Model::Scout => &SCOUT[..],
                Model::Digger => &DIGGER[..],
                Model::Crusher => &CRUSHER[..],
            };
            draw_rover(screen, drone.body, art, drone.model.paint(), self.clock);
        }
        if let Player::Driving { body, shield, .. } = self.player {
            let paint = Paint {
                main: rgb(0x6fe3e1),
                shade: rgb(0x2b8a95),
            };
            draw_rover(screen, body, &ROVER, paint, self.clock);
            if shield > 0 && self.clock / 4 % 2 == 0 {
                screen.frame(body.x - 1, body.y - 1, BODY + 2, BODY + 2, rgb(0xf0f2ee));
            }
        }

        for shot in &self.shots {
            let color = match shot.side {
                Side::Player => rgb(0xd9fffb),
                Side::Drones => rgb(0xffc857),
            };
            let (dx, dy) = shot.facing.step();
            screen.rect(shot.x - 1, shot.y - 1, 3, 3, color);
            screen.rect(shot.x - 1 - dx * 3, shot.y - 1 - dy * 3, 2, 2, color);
        }
        for blast in &self.blasts {
            let radius = blast.radius * (4 + blast.age) / 18;
            screen.disc(blast.x, blast.y, radius, rgb(0xffc857));
            screen.disc(blast.x, blast.y, radius / 2, rgb(0xf0f2ee));
        }
    }

    fn stats(&self) -> Stats {
        [self.score, self.lives, self.wave, self.bags]
    }

    fn phase(&self) -> Phase {
        if self.lives == 0 || self.tower_health == 0 {
            Phase::Lost
        } else {
            Phase::Playing
        }
    }
}

impl Relay {
    fn draw_tower(&self, screen: &mut Screen) {
        let (x, y) = (TOWER_TILE.0 as i32 * BODY, TOWER_TILE.1 as i32 * BODY);
        let paint = Paint {
            main: rgb(0xe8c07d),
            shade: rgb(0x8d6b3a),
        };
        screen.sprite(x, y, &TOWER, paint, Turn::None);
        if self.clock / 20 % 2 == 0 {
            screen.rect(x + 7, y, 2, 2, rgb(0xf2545b));
        }
        for unit in 0..TOWER_HEALTH as i32 {
            let color = if unit < self.tower_health as i32 {
                rgb(0xb2f7a0)
            } else {
                rgb(0x151a24)
            };
            screen.rect(x - 8 + unit * 4, y - 5, 3, 3, color);
        }
    }
}

fn draw_ground(screen: &mut Screen, column: i32, row: i32, ground: Ground, clock: u32) {
    let (x, y) = (column * CELL, row * CELL);
    match ground {
        Ground::Sand => {
            if (column * 7 + row * 13) % 11 == 0 {
                screen.rect(x + 3, y + 4, 2, 1, rgb(0x3a5552));
            }
        }
        Ground::Hedge => {
            screen.rect(x, y, CELL, CELL, rgb(0x2f7d4f));
            screen.rect(x + 1, y + 1, 3, 2, rgb(0x5fb670));
            screen.rect(x + 5, y + 4, 2, 2, rgb(0x5fb670));
            screen.rect(x, y + 7, CELL, 1, rgb(0x1c4d3a));
        }
        Ground::Bags => {
            screen.rect(x, y, CELL, CELL, rgb(0x8d6b3a));
            screen.rect(x + 1, y + 1, 6, 2, rgb(0xe8c07d));
            screen.rect(x, y + 5, 3, 2, rgb(0xe8c07d));
            screen.rect(x + 4, y + 5, 4, 2, rgb(0xe8c07d));
        }
        Ground::Rock => {
            screen.rect(x, y, CELL, CELL, rgb(0x5d6577));
            screen.rect(x, y, CELL - 1, 2, rgb(0x8c98aa));
            screen.rect(x + 2, y + 5, 4, 1, rgb(0x3d4353));
        }
        Ground::Water => {
            screen.rect(x, y, CELL, CELL, rgb(0x27598a));
            let shift = (clock / 24) as i32 % 4;
            screen.rect(x + shift, y + 2 + column % 2 * 3, 4, 1, rgb(0x5fa3cf));
        }
        Ground::Tower => {}
    }
}

fn draw_rover(screen: &mut Screen, body: Body, art: &[&'static str], paint: Paint, clock: u32) {
    screen.sprite(body.x, body.y, art, paint, body.facing.turn());
    let blinks = clock / 8 % 2 == 0;
    if blinks {
        let (x, y) = body.center();
        screen.rect(x - 1, y - 1, 2, 2, rgb(0xf0f2ee));
    }
}

static ROVER: [&str; 16] = [
    ".......cc.......",
    ".......cc.......",
    ".kkk...cc...kkk.",
    ".kgk...ww...kgk.",
    ".kkkBBBwwBBBkkk.",
    ".kgkAAAwwAAAkgk.",
    ".kkkAABBBBAAkkk.",
    "...AABwwwwBAA...",
    "...AABwkkwBAA...",
    ".kkkABwkkwBAkkk.",
    ".kgkABwwwwBAkgk.",
    ".kkkAABBBBAAkkk.",
    ".kgkAAAAAAAAkgk.",
    ".kkkByyBByyBkkk.",
    ".kgk........kgk.",
    ".kkk........kkk.",
];

static SCOUT: [&str; 16] = [
    "................",
    ".......yy.......",
    ".......yy.......",
    "......kAAk......",
    ".kk...kAAk...kk.",
    ".gk..kAAAAk..kg.",
    ".kkBBAABBAABBkk.",
    ".gk.kABkkBAk.kg.",
    ".kk.kABkkBAk.kk.",
    ".gkBBAABBAABBkg.",
    ".kk.kAAAAAAk.kk.",
    ".gk..kAAAAk..kg.",
    ".kk...BBBB...kk.",
    "......r..r......",
    "................",
    "................",
];

static DIGGER: [&str; 16] = [
    "................",
    ".y.....yy.....y.",
    ".yy....yy....yy.",
    "..ykkkkyykkkky..",
    "kkkAAAAyyAAAAkkk",
    "dgkAAAAAAAAAAkgd",
    "kkkABBBBBBBBAkkk",
    "dgkABkkkkkkBAkgd",
    "kkkABkrkkrkBAkkk",
    "dgkABkkkkkkBAkgd",
    "kkkABBBBBBBBAkkk",
    "dgkAAAAAAAAAAkgd",
    "kkkBBAAAAAABBkkk",
    "dgk.BBBBBBBB.kgd",
    "kkk..........kkk",
    "................",
];

static CRUSHER: [&str; 16] = [
    "....yy....yy....",
    "....yy....yy....",
    "kkkkyykkkkyykkkk",
    "kdkAyyAAAAyyAkdk",
    "kgkAAAAAAAAAAkgk",
    "kdkABBBBBBBBAkdk",
    "kgkABggggggBAkgk",
    "kdkABgkkkkgBAkdk",
    "kgkABgkrrkgBAkgk",
    "kdkABgkkkkgBAkdk",
    "kgkABggggggBAkgk",
    "kdkABBBBBBBBAkdk",
    "kgkAAAAAAAAAAkgk",
    "kdkAkkAAAAkkAkdk",
    "kgkBBBBBBBBBBkgk",
    "kkkkkkkkkkkkkkkk",
];

static TOWER: [&str; 16] = [
    ".......kk.......",
    ".......AA.......",
    "..ww...AA...ww..",
    ".wggw..AA..wggw.",
    ".wggwwwAAwwwggw.",
    "..ww..kAAk..ww..",
    "......ABBA......",
    ".....kA..Ak.....",
    ".....A.BB.A.....",
    "....kABAABAk....",
    "....AB....BA....",
    "...kA.BAAB.Ak...",
    "...ABBA..ABBA...",
    "..kAB......BAk..",
    "..AAkkkkkkkkAA..",
    ".dddddddddddddd.",
];
