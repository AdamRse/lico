//! Compiles the gallery example and exposes the shared `.slint` folder to the UI crates
//! (`links = "lico-ui-kit"` → their build scripts read `DEP_LICO_UI_KIT_UI_DIR`).

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;

use slint_build::{CompilerConfiguration, DefaultTranslationContext};

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let ui = manifest.join("ui");
    println!("cargo::metadata=ui_dir={}", ui.display());

    let config = CompilerConfiguration::new()
        .with_library_paths(HashMap::from([(
            "lico-ui".to_owned(),
            ui.join("lib.slint"),
        )]))
        .with_bundled_translations(manifest.join("../../i18n"))
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("examples/gallery.slint", config)?;
    Ok(())
}
