//! SessionBackend implementations (SDDM, fallback) and console/desktop mode switching, plus
//! power actions (`SystemdPower`). Uses loginctl/systemd and freedesktop session files, never KDE APIs.
//! Session backends are filled in by later roadmap steps (17-19).

pub mod power;

pub use power::SystemdPower;
