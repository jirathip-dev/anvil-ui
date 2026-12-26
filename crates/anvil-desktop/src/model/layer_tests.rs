use std::path::Path;

#[test]
fn the_model_never_names_the_ui_that_only_macos_has() -> std::io::Result<()> {
    let ui = ["crate", "::ui"].concat();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src/model")];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let source = std::fs::read_to_string(&path)?;
                assert!(!source.contains(&ui), "{}", path.display());
                read += 1;
            }
        }
    }
    assert!(read > 1);
    Ok(())
}
