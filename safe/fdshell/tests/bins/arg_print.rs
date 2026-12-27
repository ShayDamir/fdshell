// mutants: --include-test wordsplit
fn main() {
    for arg in std::env::args().skip(1) {
        print!("[{arg}] ");
    }
    println!();
}
