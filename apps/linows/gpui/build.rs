//! Puts the app icon and the version details in the Windows exe. Shortcuts and
//! Explorer take the icon from there, and gpui loads the window icon from
//! resource 1. The version details are what Explorer and antivirus scanners
//! read to tell who published the file.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows::embed_resources();
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    const RESOURCES: &str = "lookapp.rc";
    const ICON: &str = "../icons/icon.ico";
    /// Same source as the version the app reports, see backend/build.rs.
    const VERSION_ENV: &str = "LOOK_VERSION";
    /// The header `lookapp.rc` includes for the two macros below.
    const VERSION_HEADER: &str = "look_version.h";
    /// A Windows file version is always four numbers.
    const VERSION_PARTS: usize = 4;

    pub fn embed_resources() {
        println!("cargo:rerun-if-changed={RESOURCES}");
        println!("cargo:rerun-if-changed={ICON}");
        println!("cargo:rerun-if-env-changed={VERSION_ENV}");

        let version = std::env::var(VERSION_ENV)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
        let header = format!(
            "#define LOOK_VERSION_NUMBERS {}\n#define LOOK_VERSION_STRING \"{version}\"\n",
            version_numbers(&version)
        );
        std::fs::write(Path::new(&out_dir).join(VERSION_HEADER), header)
            .expect("write the version header");

        embed_resource::compile(RESOURCES, embed_resource::ParamsIncludeDirs([&out_dir]))
            .manifest_optional()
            .unwrap();
    }

    /// `1.2.3` becomes `1,2,3,0`. A part that is not a plain number, such as
    /// the `3-rc1` of a pre-release, keeps its leading digits.
    fn version_numbers(version: &str) -> String {
        let mut parts: Vec<String> = version
            .split('.')
            .take(VERSION_PARTS)
            .map(|part| {
                let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<u16>().unwrap_or(0).to_string()
            })
            .collect();
        parts.resize(VERSION_PARTS, "0".to_string());
        parts.join(",")
    }
}
