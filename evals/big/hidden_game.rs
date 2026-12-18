use crypt::{Action, Dir, Game, Weapon};

fn wait(game: &mut Game, turns: usize) {
    for _ in 0..turns {
        game.act(Action::Wait);
    }
}

#[test]
fn hidden_parse_rejects_bad_levels() {
    assert!(Game::parse("###\n#.#\n###").is_err(), "no player");
    assert!(Game::parse("#@@#").is_err(), "two players");
    assert!(Game::parse("###\n#@\n###").is_err(), "rows of different length");
    assert!(Game::parse("#@x#").is_err(), "an unknown cell");
    assert!(Game::parse("#@.rzs!pha#").is_ok());
}

#[test]
fn hidden_render_gives_the_level_back() {
    let level = "######\n#@.rz#\n#s!ph#\n#a...#\n######";
    assert_eq!(Game::parse(level).unwrap().render(), level);
    assert_eq!(Game::parse("#@#\n").unwrap().render(), "#@#", "no newline at the end");
}

#[test]
fn hidden_the_player_starts_with_ten_hp_and_fists() {
    let mut game = Game::parse("#@.r#").unwrap();
    assert_eq!((game.hp(), game.ammo(), game.score(), game.turn()), (10, 0, 0, 0));
    assert_eq!(game.weapon(), Weapon::Fist);
    assert!(!game.select(Weapon::Pistol), "not picked up yet");
    assert!(!game.select(Weapon::Shotgun));
    assert_eq!(game.weapon(), Weapon::Fist);
    assert_eq!(game.enemies(), [('r', 3, 0, 2)]);
    assert!(!game.won() && !game.dead());
}

#[test]
fn hidden_walls_and_failed_shots_cost_no_turn() {
    let mut game = Game::parse("###\n#@#\n###").unwrap();
    for dir in [Dir::Up, Dir::Down, Dir::Left, Dir::Right] {
        game.act(Action::Move(dir));
    }
    game.act(Action::Shoot(Dir::Up));
    assert_eq!((game.player(), game.turn()), ((1, 1), 0));
    let mut open = Game::parse("@.").unwrap();
    open.act(Action::Move(Dir::Left));
    assert_eq!((open.player(), open.turn()), ((0, 0), 0), "outside the level is a wall");
    open.act(Action::Wait);
    assert_eq!(open.turn(), 1);
}

#[test]
fn hidden_items_are_picked_up() {
    let mut game = Game::parse("#@!pha.#").unwrap();
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.hp(), 10, "never above 10");
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.ammo(), 6);
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.ammo(), 10);
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.ammo(), 16);
    assert_eq!(game.render(), "#....@.#");
    assert!(game.select(Weapon::Pistol) && game.weapon() == Weapon::Pistol);
    assert!(game.select(Weapon::Shotgun) && game.weapon() == Weapon::Shotgun);
    assert!(!game.won(), "no enemies killed, no win");
}

#[test]
fn hidden_a_medkit_heals_five() {
    // The shooter hits for 2 every turn it sees the player.
    let mut game = Game::parse("#@.!...s#").unwrap();
    wait(&mut game, 3);
    assert_eq!(game.hp(), 4);
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.hp(), 2);
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.hp(), 5, "2 + 5, then the shot");
}

#[test]
fn hidden_punches_kill_and_score() {
    let mut game = Game::parse("#@r#").unwrap();
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.player(), (1, 0), "bumping into an enemy attacks it");
    assert_eq!(game.enemies(), [('r', 2, 0, 1)]);
    assert_eq!(game.hp(), 9, "the rat bites back");
    game.act(Action::Move(Dir::Right));
    assert!(game.enemies().is_empty());
    assert_eq!((game.score(), game.hp(), game.turn()), (10, 9, 2));
    assert!(game.won());
    game.act(Action::Wait);
    assert_eq!(game.turn(), 2, "nothing happens after the win");
}

#[test]
fn hidden_rats_chase_along_the_longer_axis_first() {
    let mut game = Game::parse("#######\n#@....#\n#.....#\n#....r#\n#######").unwrap();
    game.act(Action::Wait);
    assert_eq!(game.enemies(), [('r', 4, 3, 2)]);
    let mut blocked = Game::parse("#####\n#@..#\n##r.#\n#####").unwrap();
    blocked.act(Action::Wait);
    assert_eq!(blocked.enemies(), [('r', 2, 1, 2)], "a wall on the first axis: the other one");
    blocked.act(Action::Wait);
    assert_eq!(blocked.hp(), 9);
    let mut stuck = Game::parse("#@#r#").unwrap();
    stuck.act(Action::Wait);
    assert_eq!(stuck.enemies(), [('r', 3, 0, 2)], "no way: it stays");
}

#[test]
fn hidden_enemies_act_in_reading_order() {
    let mut game = Game::parse("#@..rr#").unwrap();
    game.act(Action::Wait);
    assert_eq!(game.enemies(), [('r', 3, 0, 2), ('r', 4, 0, 2)]);
    // Both want (1, 1): the upper one moves first and takes it.
    let mut game = Game::parse("#@..#\n#.r.#\n#r..#").unwrap();
    game.act(Action::Wait);
    assert_eq!(game.enemies(), [('r', 1, 1, 2), ('r', 1, 2, 2)]);
}

#[test]
fn hidden_zombies_act_on_even_turns_and_hit_hard() {
    let mut game = Game::parse("#@.z#").unwrap();
    game.act(Action::Wait);
    assert_eq!(game.enemies(), [('z', 3, 0, 6)], "turn 1: it waits");
    game.act(Action::Wait);
    assert_eq!(game.enemies(), [('z', 2, 0, 6)], "turn 2: it steps");
    game.act(Action::Wait);
    assert_eq!(game.hp(), 10);
    game.act(Action::Wait);
    assert_eq!(game.hp(), 7);
}

#[test]
fn hidden_shooters_need_a_clear_line_within_six() {
    let mut game = Game::parse("#@...s#").unwrap();
    game.act(Action::Wait);
    assert_eq!(game.hp(), 8);
    assert_eq!(game.enemies(), [('s', 5, 0, 4)], "a shooter never moves");
    let mut wall = Game::parse("#@.#.s#").unwrap();
    wall.act(Action::Wait);
    assert_eq!(wall.hp(), 10, "a wall in between");
    let mut cover = Game::parse("#@.z.s#").unwrap();
    cover.act(Action::Wait);
    assert_eq!(cover.hp(), 10, "an enemy in between");
    let mut far = Game::parse("#@......s#").unwrap();
    far.act(Action::Wait);
    assert_eq!(far.hp(), 10, "seven cells away");
    let mut column = Game::parse("#@#\n#.#\n#.#\n#s#").unwrap();
    column.act(Action::Wait);
    assert_eq!(column.hp(), 8, "along a column too");
    let mut aside = Game::parse("#@..#\n#..s#").unwrap();
    aside.act(Action::Wait);
    assert_eq!(aside.hp(), 10, "not in line");
}

#[test]
fn hidden_the_pistol_hits_the_first_enemy_in_line() {
    let mut game = Game::parse("#@p....r#").unwrap();
    game.act(Action::Shoot(Dir::Right));
    assert_eq!(game.turn(), 0, "fists do not shoot");
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.enemies(), [('r', 6, 0, 2)]);
    assert!(game.select(Weapon::Pistol));
    game.act(Action::Shoot(Dir::Right));
    assert!(game.won());
    assert_eq!((game.ammo(), game.score(), game.turn()), (5, 10, 2));
    let mut wall = Game::parse("#@p#r#").unwrap();
    wall.act(Action::Move(Dir::Right));
    wall.select(Weapon::Pistol);
    wall.act(Action::Shoot(Dir::Right));
    assert_eq!(wall.enemies(), [('r', 4, 0, 2)], "a wall stops the bullet");
    assert_eq!((wall.ammo(), wall.turn()), (5, 2), "a miss still costs a bullet and a turn");
    let mut two = Game::parse("#@p.zz#").unwrap();
    two.act(Action::Move(Dir::Right));
    two.select(Weapon::Pistol);
    two.act(Action::Shoot(Dir::Right));
    assert_eq!(two.enemies(), [('z', 3, 0, 3), ('z', 4, 0, 6)], "only the first one is hit; then both step");
}

#[test]
fn hidden_the_shotgun_hurts_less_far_away() {
    let mut game = Game::parse("#@h..z#").unwrap();
    game.act(Action::Move(Dir::Right));
    assert_eq!(game.ammo(), 4);
    assert!(game.select(Weapon::Shotgun));
    game.act(Action::Shoot(Dir::Right));
    assert_eq!(game.enemies(), [('z', 4, 0, 4)], "3 cells: 2 damage, then the zombie steps");
    game.act(Action::Shoot(Dir::Right));
    assert!(game.won(), "2 cells: 4 damage");
    assert_eq!((game.ammo(), game.score()), (0, 30));
    let mut close = Game::parse("#@hz#").unwrap();
    close.act(Action::Move(Dir::Right));
    close.select(Weapon::Shotgun);
    close.act(Action::Shoot(Dir::Right));
    assert!(close.won(), "next to it: 6 damage");
    let mut far = Game::parse("#@h....z#").unwrap();
    far.act(Action::Move(Dir::Right));
    far.select(Weapon::Shotgun);
    far.act(Action::Shoot(Dir::Right));
    assert_eq!(far.enemies(), [('z', 6, 0, 6)], "5 cells: out of range; then the zombie steps");
    far.act(Action::Shoot(Dir::Right));
    assert_eq!(far.ammo(), 0);
    let turn = far.turn();
    far.act(Action::Shoot(Dir::Right));
    assert_eq!(far.turn(), turn, "no shells: no shot");
}

#[test]
fn hidden_the_player_dies_and_the_game_stops() {
    let mut game = Game::parse("#@z#").unwrap();
    wait(&mut game, 7);
    assert_eq!(game.hp(), 1);
    assert!(!game.dead());
    game.act(Action::Wait);
    assert!(game.dead() && game.hp() <= 0);
    assert_eq!(game.turn(), 8);
    game.act(Action::Move(Dir::Right));
    assert_eq!((game.turn(), game.enemies()), (8, vec![('z', 2, 0, 6)]), "nothing happens after death");
}
