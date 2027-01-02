//! Checks theme folders the way lookbook's CI needs: one `problem:` line each,
//! as `look-sources`' `parse_check` prints them.
//!
//!     cargo run -p look-themes --example theme_check -- themes/*/

use std::path::Path;

fn main() {
    for folder in std::env::args().skip(1) {
        for problem in look_themes::check(Path::new(&folder)) {
            println!("problem: {folder}: {problem}");
        }
    }
}
