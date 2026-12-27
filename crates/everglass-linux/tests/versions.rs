//! A window of winit is known by where its surface is in memory, which only holds when both use the same Wayland library.

#[test]
fn winit_and_the_dropped_files_have_the_same_wayland() {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap();
    for name in ["wayland-backend", "wayland-client"] {
        let versions: Vec<&str> = lock
            .split("[[package]]")
            .filter(|p| p.lines().any(|l| l == format!("name = \"{name}\"")))
            .filter_map(|p| p.lines().find(|l| l.starts_with("version")))
            .collect();
        assert_eq!(versions.len(), 1, "{name} is there as {versions:?}: files dropped on Wayland would no longer reach the app");
    }
}
