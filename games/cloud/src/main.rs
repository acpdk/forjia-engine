//! EXPERIMENT, not for merging. See README.md.
//!
//! `cloud record SCENE CAMERA PICTURES WIDTH HEIGHT FOLDER` saves pictures, depth, moves and cameras.
//! `cloud serve MODE FPS SECONDS WIDTH HEIGHT LOAD ENCODER` measures from a press until its video is ready.
mod game;
mod record;
mod serve;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |index: usize| args[index].parse::<u32>().unwrap();
    match args[0].as_str() {
        "record" => record::record(&args[1], &args[2], number(3), (number(4), number(5)), &args[6]),
        "serve" => {
            serve::serve(&args[1], number(2), number(3), (number(4), number(5)), number(6), &args[7]);
        }
        other => panic!("unknown {other}"),
    }
}
