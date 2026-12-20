//! Charter guards: `theme.slint` holds exactly the colors of `docs/ai/design.md`, and no other
//! `.slint` file of the kit contains a literal color (components must use `Theme.*`).
#![allow(clippy::unwrap_used)] // test helpers outside #[test] functions

use std::fs;
use std::path::{Path, PathBuf};

fn kit_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn slint_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "slint"))
        .collect();
    files.sort();
    files
}

/// Literal colors in Slint code (comments stripped): `#rgb…` hex or color functions.
fn color_literals(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in source.lines() {
        let code = line.split("//").next().unwrap_or("");
        for (i, _) in code.match_indices('#') {
            let hex: String = code[i + 1..]
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .collect();
            if [3, 4, 6, 8].contains(&hex.len()) {
                found.push(format!("#{hex}"));
            }
        }
        for func in ["rgb(", "rgba(", "hsv(", "hsl("] {
            if code.contains(func) {
                found.push(func.to_owned());
            }
        }
    }
    found
}

#[test]
fn no_literal_color_outside_theme() {
    let mut dirs = vec![kit_dir().join("ui"), kit_dir().join("examples")];
    for ui in ["ui-console", "ui-desktop"] {
        dirs.push(kit_dir().join("..").join(ui).join("ui"));
    }
    for dir in dirs.iter().filter(|d| d.is_dir()) {
        for file in slint_files(dir) {
            if file.file_name().is_some_and(|n| n == "theme.slint") {
                continue;
            }
            let literals = color_literals(&fs::read_to_string(&file).unwrap());
            assert!(
                literals.is_empty(),
                "{} uses literal colors {literals:?}: use Theme tokens",
                file.display()
            );
        }
    }
}

/// `(token, #RRGGBB[AA])` from the color table of design.md; "@ 55 %" becomes an alpha byte.
fn design_colors() -> Vec<(String, String)> {
    let design = fs::read_to_string(kit_dir().join("../../docs/ai/design.md")).unwrap();
    let mut colors = Vec::new();
    for line in design.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 4 || !cells[2].starts_with("`#") {
            continue;
        }
        let token = cells[1].trim_matches('`').to_owned();
        let mut parts = cells[2].split('@');
        let mut hex = parts
            .next()
            .unwrap()
            .trim()
            .trim_matches('`')
            .to_uppercase();
        if let Some(percent) = parts.next() {
            let p: f64 = percent.trim().trim_end_matches('%').trim().parse().unwrap();
            hex.push_str(&format!("{:02X}", (p * 255.0 / 100.0).round() as u8));
        }
        colors.push((token, hex));
    }
    colors
}

#[test]
fn theme_matches_design_colors() {
    let theme = fs::read_to_string(kit_dir().join("ui/theme.slint")).unwrap();
    let colors = design_colors();
    assert_eq!(colors.len(), 14, "design.md color table changed");
    for (token, hex) in colors {
        let expected = format!("out property <color> {token}: {hex};");
        assert!(
            theme.contains(&expected),
            "theme.slint must contain `{expected}`"
        );
    }
}

#[test]
fn literal_detection() {
    assert_eq!(color_literals("background: #1A2240;"), ["#1A2240"]);
    assert_eq!(color_literals("c: rgb(1, 2, 3);"), ["rgb("]);
    assert!(color_literals("// #FFFFFF in a comment").is_empty());
    assert!(color_literals("text: \"#1\";").is_empty());
}
