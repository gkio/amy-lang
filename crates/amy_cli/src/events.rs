//! Waits until something happens to the files of a program.
#[cfg(target_os = "macos")]
pub use kqueue::Events;
#[cfg(not(target_os = "macos"))]
pub use polling::Events;

#[cfg(target_os = "macos")]
mod kqueue {
    use amy_driver::loader::Loads;
    use std::collections::BTreeSet;
    use std::fs::{File, OpenOptions};
    use std::io::{Error, Result};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;
    use std::time::Duration;

    pub struct Events {
        queue: OwnedFd,
        /// The system watches them for as long as they are open.
        _open: Vec<File>,
    }

    /// `struct kevent`
    #[repr(C)]
    struct Event {
        file: usize,
        filter: i16,
        flags: u16,
        what: u32,
        data: isize,
        user: usize,
    }

    impl Event {
        /// Everything that happens to a file, each time.
        fn of(file: usize) -> Event {
            const VNODE: i16 = -4;
            const ADD_AND_CLEAR: u16 = 0x1 | 0x20;
            const DELETE_WRITE_EXTEND_ATTRIBUTES_RENAME: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x20;
            Event { file, filter: VNODE, flags: ADD_AND_CLEAR, what: DELETE_WRITE_EXTEND_ATTRIBUTES_RENAME, data: 0, user: 0 }
        }
    }

    /// `struct timespec`
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanoseconds: i64,
    }

    unsafe extern "C" {
        fn kqueue() -> i32;
        fn kevent(queue: i32, changes: *const Event, changed: i32, events: *mut Event, room: i32, limit: *const Time) -> i32;
    }

    impl Events {
        /// Watches the files and their folders, where missing files appear and others are replaced.
        pub fn of(loads: &Loads) -> Result<Events> {
            const ONLY_EVENTS: i32 = 0x8000;
            let folder = |path: &Path| path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(".".as_ref()).to_path_buf();
            let paths: BTreeSet<_> = loads.iter().flat_map(|(path, _)| [path.clone(), folder(path)]).collect();
            // What is missing, or more than a process may open, is found by looking again.
            let open = |path| OpenOptions::new().read(true).custom_flags(ONLY_EVENTS).open(path).ok();
            // SAFETY: a new queue belongs to nobody else.
            let queue = unsafe {
                match kqueue() {
                    -1 => return Err(Error::last_os_error()),
                    queue => OwnedFd::from_raw_fd(queue),
                }
            };
            let events = Events { queue, _open: paths.into_iter().filter_map(open).collect() };
            let changes: Vec<Event> = events._open.iter().map(|file| Event::of(file.as_raw_fd() as usize)).collect();
            events.exchange(&changes, &mut [], Duration::ZERO)?;
            Ok(events)
        }

        /// Returns when something happened, or after `limit`. What it was shows in the files.
        pub fn wait(&self, limit: Duration) {
            // Fails if a signal interrupts it, which is a reason to return as well.
            let _ = self.exchange(&[], &mut [Event::of(0)], limit);
        }

        fn exchange(&self, changes: &[Event], events: &mut [Event], limit: Duration) -> Result<()> {
            let limit = Time { seconds: limit.as_secs() as i64, nanoseconds: limit.subsec_nanos().into() };
            let (changed, room) = (changes.len() as i32, events.len() as i32);
            // SAFETY: both types are those of C, and it gets the lengths of both slices.
            match unsafe { kevent(self.queue.as_raw_fd(), changes.as_ptr(), changed, events.as_mut_ptr(), room, &limit) } {
                -1 => Err(Error::last_os_error()),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod polling {
    use amy_driver::loader::Loads;
    use std::time::Duration;

    // ponytail: looks at the files every 10 ms, which finds a change after 5 on average; `inotify` if that is too much.
    pub struct Events;

    impl Events {
        pub fn of(_: &Loads) -> std::io::Result<Events> {
            Ok(Events)
        }

        pub fn wait(&self, limit: Duration) {
            std::thread::sleep(limit.min(Duration::from_millis(10)));
        }
    }
}
