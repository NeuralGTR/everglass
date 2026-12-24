//! `cargo run -p player -- film.mp4`, on Linux with `--features sound` to hear it.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::env::args_os().skip(1).map(std::path::PathBuf::from).find(|f| f.extension().is_some_and(|e| e == "mp4"));
    everglass::run("Player", player::Player::with(file))
}
