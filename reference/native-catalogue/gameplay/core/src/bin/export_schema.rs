fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&enedi_core::schema()).unwrap()
    );
}
