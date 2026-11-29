//! Prints the v3.1 outer layer test vectors. `cargo run > vectors-v3.1.txt` refreshes the committed copy.
fn main() {
    print!("{}", yap_outer_layer_vectors::v31::render());
}
