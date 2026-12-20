//! Locks the vault when the screen locks or the Mac goes to sleep.
//! A background thread watches both, so it works even when the window is hidden:
//! it locks the vault itself and leaves a flag for the interface, which then drops the index and says so.
use crate::vault::Vault;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
}

static LOCKED: AtomicBool = AtomicBool::new(false);

/// Is the screen locked (login window or screen saver with password)?
pub fn screen_locked() -> bool {
    unsafe {
        let d = CGSessionCopyCurrentDictionary();
        if d.is_null() {
            return false;
        }
        let dict: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(d);
        let key = CFString::from_static_string("CGSSessionScreenIsLocked");
        match dict.find(&key) {
            Some(v) => {
                if let Some(b) = v.downcast::<CFBoolean>() {
                    bool::from(b)
                } else if let Some(n) = v.downcast::<CFNumber>() {
                    n.to_i64().unwrap_or(0) != 0
                } else {
                    false
                }
            }
            None => false,
        }
    }
}

/// The wall clock moved much more than the monotonic one (which stops during sleep): the Mac slept.
fn slept(wall: Duration, mono: Duration) -> bool {
    wall > mono + Duration::from_secs(8)
}

/// Starts the watcher. `repaint` wakes the interface after a lock.
pub fn spawn(vault: Arc<Mutex<Vault>>, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let (mut wall, mut mono) = (SystemTime::now(), Instant::now());
        let mut was_locked = screen_locked();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let (w2, m2) = (SystemTime::now(), Instant::now());
            let did_sleep = w2.duration_since(wall).map(|w| slept(w, m2.duration_since(mono))).unwrap_or(false);
            (wall, mono) = (w2, m2);
            let locked = screen_locked();
            let fire = did_sleep || (locked && !was_locked);
            was_locked = locked;
            if fire {
                let mut v = vault.lock().unwrap_or_else(|e| e.into_inner());
                if v.is_unlocked() {
                    v.lock();
                    drop(v);
                    crate::config::log(if did_sleep { "vault locked: the Mac went to sleep" } else { "vault locked: the screen was locked" });
                    LOCKED.store(true, Ordering::SeqCst);
                    repaint();
                }
            }
        }
    });
}

/// True once if the watcher locked the vault since the last call.
pub fn take() -> bool {
    LOCKED.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_detection() {
        let s = Duration::from_secs;
        assert!(!slept(s(2), s(2)));
        assert!(!slept(s(5), s(2)));
        assert!(slept(s(600), s(2)));
    }
    #[test]
    fn session_dictionary_is_readable() {
        // no assertion on the value (it depends on the session): it must not crash
        let _ = screen_locked();
    }
}
