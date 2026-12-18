use crypt::{Action, Dir, Game, Weapon};
use std::io::BufRead;

const LEVEL: &str = "############\n#@..#....s.#\n#.p.#.##...#\n#...r.##.z.#\n#!..#....h.#\n##.###.#####\n#a...r.....#\n############";

fn show(game: &Game) {
    println!("{}\nHP: {}, патроны: {}, очки: {}", game.render(), game.hp(), game.ammo(), game.score());
}

fn dir(c: char) -> Option<Dir> {
    match c {
        'w' => Some(Dir::Up),
        's' => Some(Dir::Down),
        'a' => Some(Dir::Left),
        'd' => Some(Dir::Right),
        _ => None,
    }
}

fn main() {
    let text = match std::env::args().nth(1) {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(1)
        }),
        None => LEVEL.to_string(),
    };
    let mut game = match Game::parse(&text) {
        Ok(game) => game,
        Err(e) => {
            eprintln!("Ошибка уровня: {e}");
            std::process::exit(1)
        }
    };
    show(&game);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let command: Vec<char> = line.trim().chars().collect();
        match command.as_slice() {
            ['q'] => break,
            ['.'] => game.act(Action::Wait),
            ['1'] => {
                game.select(Weapon::Fist);
            }
            ['2'] => {
                game.select(Weapon::Pistol);
            }
            ['3'] => {
                game.select(Weapon::Shotgun);
            }
            ['f', d] => match dir(*d) {
                Some(d) => game.act(Action::Shoot(d)),
                None => continue,
            },
            [d] => match dir(*d) {
                Some(d) => game.act(Action::Move(d)),
                None => continue,
            },
            _ => continue,
        }
        show(&game);
        if game.won() {
            println!("Победа! Очки: {}, ходов: {}", game.score(), game.turn());
            return;
        }
        if game.dead() {
            println!("Игра окончена. Очки: {}", game.score());
            return;
        }
    }
}
