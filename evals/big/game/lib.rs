//! A turn-based console roguelike: the reference solution of the
//! `crypt-roguelike` control task.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    Fist,
    Pistol,
    Shotgun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Move(Dir),
    Shoot(Dir),
    Wait,
}

struct Enemy {
    kind: char,
    x: usize,
    y: usize,
    hp: i32,
}

impl Enemy {
    fn damage(&self) -> i32 {
        match self.kind {
            'r' => 1,
            'z' => 3,
            _ => 2,
        }
    }
    fn points(&self) -> u32 {
        match self.kind {
            'r' => 10,
            'z' => 30,
            _ => 20,
        }
    }
}

pub struct Game {
    /// Walls, floor and items; enemies and the player are kept apart.
    cells: Vec<Vec<char>>,
    enemies: Vec<Enemy>,
    player: (usize, usize),
    hp: i32,
    ammo: u32,
    weapon: Weapon,
    pistol: bool,
    shotgun: bool,
    score: u32,
    turn: u32,
    won: bool,
}

fn offset(x: usize, y: usize, dir: Dir) -> Option<(usize, usize)> {
    match dir {
        Dir::Up => Some((x, y.checked_sub(1)?)),
        Dir::Down => Some((x, y + 1)),
        Dir::Left => Some((x.checked_sub(1)?, y)),
        Dir::Right => Some((x + 1, y)),
    }
}

impl Game {
    pub fn parse(text: &str) -> Result<Game, String> {
        let mut cells: Vec<Vec<char>> = Vec::new();
        let mut enemies = Vec::new();
        let mut player = None;
        for (y, line) in text.lines().enumerate() {
            let mut row = Vec::new();
            for (x, c) in line.chars().enumerate() {
                match c {
                    '@' => {
                        if player.is_some() {
                            return Err("more than one player".into());
                        }
                        player = Some((x, y));
                        row.push('.');
                    }
                    'r' | 'z' | 's' => {
                        let hp = match c {
                            'r' => 2,
                            'z' => 6,
                            _ => 4,
                        };
                        enemies.push(Enemy { kind: c, x, y, hp });
                        row.push('.');
                    }
                    '#' | '.' | '!' | 'p' | 'h' | 'a' => row.push(c),
                    other => return Err(format!("unknown cell {other:?}")),
                }
            }
            if cells.first().is_some_and(|first| first.len() != row.len()) {
                return Err("rows of different length".into());
            }
            cells.push(row);
        }
        let player = player.ok_or("no player")?;
        Ok(Game { cells, enemies, player, hp: 10, ammo: 0, weapon: Weapon::Fist, pistol: false, shotgun: false, score: 0, turn: 0, won: false })
    }

    fn cell(&self, x: usize, y: usize) -> char {
        self.cells.get(y).and_then(|r| r.get(x)).copied().unwrap_or('#')
    }
    fn enemy_at(&self, x: usize, y: usize) -> Option<usize> {
        self.enemies.iter().position(|e| (e.x, e.y) == (x, y))
    }
    fn hit(&mut self, index: usize, damage: i32) {
        self.enemies[index].hp -= damage;
        if self.enemies[index].hp <= 0 {
            let enemy = self.enemies.remove(index);
            self.score += enemy.points();
            if self.enemies.is_empty() {
                self.won = true;
            }
        }
    }

    pub fn act(&mut self, action: Action) {
        if self.won || self.dead() {
            return;
        }
        let (x, y) = self.player;
        match action {
            Action::Wait => {}
            Action::Move(dir) => {
                let Some((nx, ny)) = offset(x, y, dir) else { return };
                if let Some(index) = self.enemy_at(nx, ny) {
                    self.hit(index, 1);
                } else {
                    match self.cell(nx, ny) {
                        '#' => return,
                        '!' => self.hp = (self.hp + 5).min(10),
                        'p' => {
                            self.pistol = true;
                            self.ammo += 6;
                        }
                        'h' => {
                            self.shotgun = true;
                            self.ammo += 4;
                        }
                        'a' => self.ammo += 6,
                        _ => {}
                    }
                    self.cells[ny][nx] = '.';
                    self.player = (nx, ny);
                }
            }
            Action::Shoot(dir) => {
                let (cost, range) = match self.weapon {
                    Weapon::Fist => return,
                    Weapon::Pistol => (1, 8),
                    Weapon::Shotgun => (2, 4),
                };
                if self.ammo < cost {
                    return;
                }
                self.ammo -= cost;
                let (mut cx, mut cy) = (x, y);
                for distance in 1..=range {
                    let Some(next) = offset(cx, cy, dir) else { break };
                    (cx, cy) = next;
                    if self.cell(cx, cy) == '#' {
                        break;
                    }
                    if let Some(index) = self.enemy_at(cx, cy) {
                        let damage = match (self.weapon, distance) {
                            (Weapon::Pistol, _) => 3,
                            (_, 1) => 6,
                            (_, 2) => 4,
                            _ => 2,
                        };
                        self.hit(index, damage);
                        break;
                    }
                }
            }
        }
        self.turn += 1;
        if !self.won {
            self.enemies_act();
        }
    }

    /// A clear line from (x, y) to the player along a row or column, at
    /// most `range` cells: no wall and no other enemy between.
    fn sees_player(&self, x: usize, y: usize, range: usize) -> bool {
        let (px, py) = self.player;
        if x != px && y != py {
            return false;
        }
        let distance = x.abs_diff(px) + y.abs_diff(py);
        if distance > range {
            return false;
        }
        (1..distance).all(|step| {
            let (cx, cy) = if x == px { (x, if py > y { y + step } else { y - step }) } else { (if px > x { x + step } else { x - step }, y) };
            self.cell(cx, cy) != '#' && self.enemy_at(cx, cy).is_none()
        })
    }

    fn free(&self, x: usize, y: usize) -> bool {
        self.cell(x, y) != '#' && self.enemy_at(x, y).is_none() && (x, y) != self.player
    }

    fn enemies_act(&mut self) {
        let mut order: Vec<(usize, usize)> = self.enemies.iter().map(|e| (e.y, e.x)).collect();
        order.sort();
        for (y, x) in order {
            let Some(index) = self.enemy_at(x, y) else { continue };
            let (px, py) = self.player;
            let enemy = &self.enemies[index];
            match enemy.kind {
                's' => {
                    if self.sees_player(x, y, 6) {
                        self.hp -= enemy.damage();
                    }
                }
                'z' if self.turn % 2 == 1 => {}
                _ => {
                    if x.abs_diff(px) + y.abs_diff(py) == 1 {
                        self.hp -= enemy.damage();
                    } else {
                        let (dx, dy) = (px as i64 - x as i64, py as i64 - y as i64);
                        let horizontal = (if dx > 0 { x + 1 } else { x.saturating_sub(1) }, y);
                        let vertical = (x, if dy > 0 { y + 1 } else { y.saturating_sub(1) });
                        let tries = if dx.abs() >= dy.abs() { [(dx != 0, horizontal), (dy != 0, vertical)] } else { [(dy != 0, vertical), (dx != 0, horizontal)] };
                        if let Some((_, (nx, ny))) = tries.into_iter().find(|(ok, (nx, ny))| *ok && self.free(*nx, *ny)) {
                            self.enemies[index].x = nx;
                            self.enemies[index].y = ny;
                        }
                    }
                }
            }
            if self.dead() {
                return;
            }
        }
    }

    pub fn select(&mut self, weapon: Weapon) -> bool {
        let owned = match weapon {
            Weapon::Fist => true,
            Weapon::Pistol => self.pistol,
            Weapon::Shotgun => self.shotgun,
        };
        if owned {
            self.weapon = weapon;
        }
        owned
    }

    pub fn weapon(&self) -> Weapon {
        self.weapon
    }
    pub fn hp(&self) -> i32 {
        self.hp
    }
    pub fn ammo(&self) -> u32 {
        self.ammo
    }
    pub fn score(&self) -> u32 {
        self.score
    }
    pub fn turn(&self) -> u32 {
        self.turn
    }
    pub fn player(&self) -> (usize, usize) {
        self.player
    }
    pub fn won(&self) -> bool {
        self.won
    }
    pub fn dead(&self) -> bool {
        self.hp <= 0
    }
    pub fn enemies(&self) -> Vec<(char, usize, usize, i32)> {
        let mut all: Vec<_> = self.enemies.iter().map(|e| (e.kind, e.x, e.y, e.hp)).collect();
        all.sort_by_key(|e| (e.2, e.1));
        all
    }

    pub fn render(&self) -> String {
        self.cells
            .iter()
            .enumerate()
            .map(|(y, row)| {
                row.iter()
                    .enumerate()
                    .map(|(x, c)| if (x, y) == self.player { '@' } else { self.enemy_at(x, y).map(|i| self.enemies[i].kind).unwrap_or(*c) })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_costs_no_turn() {
        let mut game = Game::parse("###\n#@#\n###").unwrap();
        game.act(Action::Move(Dir::Up));
        assert_eq!((game.player(), game.turn()), ((1, 1), 0));
    }

    #[test]
    fn a_rat_dies_from_two_punches() {
        let mut game = Game::parse("#@r#").unwrap();
        game.act(Action::Move(Dir::Right));
        game.act(Action::Move(Dir::Right));
        assert!(game.won());
        assert_eq!((game.score(), game.hp()), (10, 9));
    }

    #[test]
    fn a_shotgun_hurts_less_far_away() {
        let mut game = Game::parse("#@h..z#").unwrap();
        game.act(Action::Move(Dir::Right));
        assert!(game.select(Weapon::Shotgun));
        game.act(Action::Shoot(Dir::Right));
        assert_eq!(game.enemies(), [('z', 4, 0, 4)]);
    }
}
