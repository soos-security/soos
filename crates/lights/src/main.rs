//! `soos-lights`: the intruder alarm lights through OpenRGB (GitHub #743 part 3).

#![forbid(unsafe_code)]

fn main() {
    std::process::exit(soos_lights::cli::main_with(
        std::env::args().skip(1).collect(),
    ));
}
