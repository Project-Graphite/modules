use graphite_mods::Limits;
use std::fs;
use std::path::Path;

#[test]
fn the_library_names_no_app_and_no_mod() {
    let names = [
        "slate",
        "duet",
        "lattice",
        "beacon",
        "stagehand",
        "strata",
        "agents",
        "spotify",
        "dice",
        "assistant",
    ];
    for entry in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap().to_lowercase();
        for word in text
            .split("\nmod tests {")
            .next()
            .unwrap()
            .split(|letter: char| !letter.is_ascii_alphanumeric())
        {
            assert!(!names.contains(&word), "{} names {word}", path.display());
        }
    }
}

#[test]
fn the_documentation_lists_the_limits_as_they_are() {
    let text =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/standard.md"))
            .unwrap();
    assert!(
        text.replace("\r\n", "\n").contains(&Limits::table()),
        "write this table into docs/standard.md:\n{}",
        Limits::table()
    );
}
