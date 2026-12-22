//! Model name of the screen on a plug (`DP-3` → `LG TV`), read from the EDID the kernel exposes
//! in `/sys/class/drm`. The sound card announces the same name for the screen's sound output.

use std::path::Path;

/// Where the kernel lists the plugs (`card1-DP-3/edid`).
pub const DRM: &str = "/sys/class/drm";

/// Model of the screen on plug `connector`; with several graphics cards the first plug of that
/// name holding a screen wins.
pub fn model(drm: &Path, connector: &str) -> Option<String> {
    std::fs::read_dir(drm)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|n| n.split_once('-'))
                .is_some_and(|(_, plug)| plug == connector)
        })
        .find_map(|entry| parse(&std::fs::read(entry.path().join("edid")).ok()?))
}

/// Name descriptor (tag 0xFC) of an EDID block: one of four 18-byte descriptors.
pub fn parse(edid: &[u8]) -> Option<String> {
    (54..126).step_by(18).find_map(|start| {
        let block = edid.get(start..start + 18)?;
        if block.get(..4)? != [0, 0, 0, 0xFC] {
            return None;
        }
        let name = String::from_utf8_lossy(block.get(5..)?);
        let name = name.split('\n').next().unwrap_or_default().trim();
        (!name.is_empty()).then(|| name.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edid(name: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 128];
        data[72..76].copy_from_slice(&[0, 0, 0, 0xFC]);
        data[77..77 + name.len()].copy_from_slice(name);
        data
    }

    #[test]
    fn name_is_read_from_its_descriptor() {
        assert_eq!(parse(&edid(b"LG TV\n       ")).as_deref(), Some("LG TV"));
        assert_eq!(parse(&edid(b"\n")), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn plug_is_found_on_any_card() {
        let dir = tempfile::tempdir().unwrap();
        for (plug, data) in [("card1-DP-3", vec![]), ("card2-DP-3", edid(b"LG TV\n"))] {
            std::fs::create_dir(dir.path().join(plug)).unwrap();
            std::fs::write(dir.path().join(plug).join("edid"), data).unwrap();
        }
        assert_eq!(model(dir.path(), "DP-3").as_deref(), Some("LG TV"));
        assert_eq!(model(dir.path(), "DP-1"), None);
    }
}
