fn main() {
    // sqlx::migrate! embeds files at compile time; rebuild when the migration
    // directory changes so a newly added migration is not silently omitted
    // from an incrementally built migration binary.
    println!("cargo:rerun-if-changed=../../migrations");
}
