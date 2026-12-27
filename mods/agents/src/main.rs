mod acts;
mod asking;
mod board;
mod launch;
mod link;
mod markdown;
mod numbers;
mod pages;
mod pipe;
mod projects;
mod reading;
mod room;
mod talk;
mod told;
mod transcript;
mod words;

fn main() {
    graphite_mod_kit::run(room::start);
}
