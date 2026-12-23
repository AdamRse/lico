//! Performance power mode while console mode runs: `PowerProfiles` (mocked in tests), done by
//! `PowerProfilesDaemon` over the system D-Bus, and `hold_performance`. The daemon itself puts
//! the former mode back when the hold ends, even after a crash: lico must not store or set it.

use std::any::Any;
use std::time::Duration;

use zbus::blocking::{Connection, connection};

const SERVICE: &str = "net.hadess.PowerProfiles";
const PATH: &str = "/net/hadess/PowerProfiles";
/// Console mode starts without it rather than waiting for a stuck daemon.
const TIMEOUT: Duration = Duration::from_secs(2);

/// Keeps the performance mode; dropping it brings the former mode back.
pub type Hold = Box<dyn Any>;

/// The power modes of the PC.
pub trait PowerProfiles {
    /// Asks for the performance mode until the result is dropped.
    fn hold(&self) -> Result<Hold, String>;
}

/// power-profiles-daemon, or tuned-ppd which answers the same calls.
pub struct PowerProfilesDaemon;

struct DaemonHold {
    connection: Connection,
    cookie: u32,
}

impl Drop for DaemonHold {
    fn drop(&mut self) {
        // Refused when the user chose another mode meanwhile: that choice stays.
        let released = self.connection.call_method(
            Some(SERVICE),
            PATH,
            Some(SERVICE),
            "ReleaseProfile",
            &(self.cookie,),
        );
        match released {
            Ok(_) => tracing::info!("performance mode released"),
            Err(err) => tracing::info!(%err, "performance mode was already released"),
        }
    }
}

impl PowerProfiles for PowerProfilesDaemon {
    fn hold(&self) -> Result<Hold, String> {
        let ask = || -> zbus::Result<DaemonHold> {
            // Its own connection: the daemon ends the hold when it closes.
            let connection = connection::Builder::system()?
                .method_timeout(TIMEOUT)
                .build()?;
            let args = ("performance", "Console mode", "lico");
            let cookie = connection
                .call_method(Some(SERVICE), PATH, Some(SERVICE), "HoldProfile", &args)?
                .body()
                .deserialize()?;
            Ok(DaemonHold { connection, cookie })
        };
        ask()
            .map(|hold| Box::new(hold) as Hold)
            .map_err(|e| e.to_string())
    }
}

/// Holds the performance mode if `wanted`; without it (no daemon, no such mode) console mode
/// runs as usual.
pub fn hold_performance(wanted: bool, profiles: &dyn PowerProfiles) -> Option<Hold> {
    if !wanted {
        return None;
    }
    profiles
        .hold()
        .inspect(|_| tracing::info!("performance mode on"))
        .inspect_err(|err| tracing::warn!(err, "performance mode not available"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// Counts the holds alive; `None` = a PC without performance mode.
    struct Fake(Option<Rc<()>>, Cell<u32>);

    impl PowerProfiles for Fake {
        fn hold(&self) -> Result<Hold, String> {
            self.1.set(self.1.get() + 1);
            let alive = self.0.clone().ok_or("no such profile")?;
            Ok(Box::new(alive))
        }
    }

    #[test]
    fn held_only_when_wanted_and_until_dropped() {
        let alive = Rc::new(());
        let fake = Fake(Some(Rc::clone(&alive)), Cell::new(0));
        assert!(hold_performance(false, &fake).is_none());
        assert_eq!(fake.1.get(), 0, "not even asked");
        let hold = hold_performance(true, &fake);
        assert_eq!(Rc::strong_count(&alive), 3);
        drop(hold);
        assert_eq!(Rc::strong_count(&alive), 2);
        assert!(hold_performance(true, &Fake(None, Cell::new(0))).is_none());
    }
}
