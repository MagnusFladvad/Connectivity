//! Stand-in used only to try the packaging pipeline.
use dioxus::prelude::*;
use std::fs;
const APP: &str = "connectivity-accounts";
fn page() -> Element {
    rsx! { h1 { "{APP}" } }
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version"] => println!("{APP} 0"),
        ["package-files", to] => {
            let id = "io.github.magnusfladvad.connectivity.accounts";
            for (file, text) in [
                (
                    format!("applications/{id}.desktop"),
                    format!(
                        "[Desktop Entry]\nType=Application\nName=Test\nExec={APP}\nIcon={id}\nCategories=Network;\n"
                    ),
                ),
                (
                    format!("icons/hicolor/scalable/apps/{id}.svg"),
                    "<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_owned(),
                ),
                (format!("licenses/{APP}/LICENSE"), "x\n".to_owned()),
            ] {
                let path = std::path::Path::new(to).join("usr/share").join(file);
                fs::create_dir_all(path.parent().expect("parent")).expect("folder");
                fs::write(path, text).expect("file");
            }
        }
        ["mcp"] => println!("{{\"serverInfo\":0}}"),
        _ => dioxus_desktop::launch::launch(page, vec![], vec![]),
    }
}
