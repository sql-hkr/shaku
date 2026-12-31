//! Being light is what Shaku is for. Raise the limit only with a reason, written into `docs/DESIGN.md`.
#[test]
fn packages() {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap();
    let n = lock.matches("\n[[package]]").count();
    assert!((100..=445).contains(&n), "{n} packages");
}
