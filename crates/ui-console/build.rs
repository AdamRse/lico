//! Compiles the console Slint UI with the shared ui-kit library (`@lico-ui`) and bundles the
//! gettext catalogs of `i18n/<lang>/LC_MESSAGES/ui-console.po`.

use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;

use slint_build::{CompilerConfiguration, DefaultTranslationContext};

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    // Set by ui-kit's build script through `links = "lico-ui-kit"`.
    let kit = PathBuf::from(std::env::var("DEP_LICO_UI_KIT_UI_DIR")?);
    let config = CompilerConfiguration::new()
        .with_library_paths(HashMap::from([(
            "lico-ui".to_owned(),
            kit.join("lib.slint"),
        )]))
        .with_bundled_translations(manifest.join("../../i18n"))
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/console.slint", config)?;
    Ok(())
}
