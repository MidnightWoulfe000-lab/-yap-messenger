//! Prints the outer layer test vectors. `cargo run > vectors.txt` refreshes
//! the committed copy.
fn main() {
    if std::env::args().any(|a| a == "--v3.1") {
        print!("{}", yap_outer_layer_vectors::v31::render());
    } else {
        print!("{}", yap_outer_layer_vectors::render());
    }
}
