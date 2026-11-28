//! Bounded in-process transport between the core (I/O side) and the UI replica, with
//! batched wake-ups: the receiver is woken once per non-empty batch, not per message.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};

use floorlight_protocol::{ClientMsg, ServerMsg};

/// Wakes the receiving side (the winit event loop, or the I/O runtime).
pub trait Waker: Send + Sync + 'static {
    fn wake(&self);
}

/// Sending failed; the message is dropped and nothing blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The queue is at capacity.
    Full,
    /// The other end was dropped.
    Closed,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Full => "in-process queue is full",
            Self::Closed => "in-process peer is gone",
        })
    }
}

impl std::error::Error for SendError {}

/// One direction: a bounded queue plus a "receiver already notified" flag.
struct Lane<T> {
    tx: SyncSender<T>,
    notified: Arc<AtomicBool>,
    waker: Arc<dyn Waker>,
}

impl<T> Lane<T> {
    fn send(&self, msg: T) -> Result<(), SendError> {
        self.tx.try_send(msg).map_err(|e| match e {
            TrySendError::Full(_) => SendError::Full,
            TrySendError::Disconnected(_) => SendError::Closed,
        })?;
        if !self.notified.swap(true, Ordering::AcqRel) {
            self.waker.wake();
        }
        Ok(())
    }
}

struct Inbox<T> {
    rx: Receiver<T>,
    notified: Arc<AtomicBool>,
}

impl<T> Inbox<T> {
    fn try_recv(&self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(m) => Some(m),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {
                // Re-arm, then look once more: a message sent between the failed receive
                // and the re-arm saw `notified == true` and did not wake us.
                self.notified.store(false, Ordering::Release);
                self.rx.try_recv().ok()
            }
        }
    }
}

fn lane<T>(waker: Arc<dyn Waker>, capacity: usize) -> (Lane<T>, Inbox<T>) {
    let (tx, rx) = sync_channel(capacity);
    let notified = Arc::new(AtomicBool::new(false));
    (
        Lane {
            tx,
            notified: notified.clone(),
            waker,
        },
        Inbox { rx, notified },
    )
}

/// Held by the I/O side (core): sends [`ServerMsg`], receives [`ClientMsg`].
pub struct ServerEnd {
    out: Lane<ServerMsg>,
    inbox: Inbox<ClientMsg>,
}

/// Held by the UI side (replica): sends [`ClientMsg`], receives [`ServerMsg`].
pub struct ClientEnd {
    out: Lane<ClientMsg>,
    inbox: Inbox<ServerMsg>,
}

/// Creates a connected pair. `server_waker` is called when the UI sends to the core,
/// `client_waker` when the core sends to the UI. Each direction holds `capacity` messages.
pub fn in_proc_pair(
    server_waker: Arc<dyn Waker>,
    client_waker: Arc<dyn Waker>,
    capacity: usize,
) -> (ServerEnd, ClientEnd) {
    let (to_client, client_inbox) = lane(client_waker, capacity);
    let (to_server, server_inbox) = lane(server_waker, capacity);
    (
        ServerEnd {
            out: to_client,
            inbox: server_inbox,
        },
        ClientEnd {
            out: to_server,
            inbox: client_inbox,
        },
    )
}

/// Default capacity of each direction.
pub const IN_PROC_CAPACITY: usize = 1024;

impl ServerEnd {
    pub fn send(&self, msg: ServerMsg) -> Result<(), SendError> {
        self.out.send(msg)
    }

    pub fn try_recv(&self) -> Option<ClientMsg> {
        self.inbox.try_recv()
    }
}

impl ClientEnd {
    pub fn send(&self, msg: ClientMsg) -> Result<(), SendError> {
        self.out.send(msg)
    }

    pub fn try_recv(&self) -> Option<ServerMsg> {
        self.inbox.try_recv()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use floorlight_protocol::{ClientMsg, ServerMsg};

    use super::*;

    #[derive(Default)]
    struct Counter(AtomicUsize);
    impl Waker for Counter {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    impl Counter {
        fn get(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn rev(n: u64) -> ServerMsg {
        ServerMsg::HouseRevision { rev: n }
    }

    fn pair(cap: usize) -> (ServerEnd, ClientEnd, Arc<Counter>, Arc<Counter>) {
        let sw = Arc::new(Counter::default());
        let cw = Arc::new(Counter::default());
        let (s, c) = in_proc_pair(sw.clone(), cw.clone(), cap);
        (s, c, sw, cw)
    }

    #[test]
    fn fifo_order() {
        let (s, c, _, _) = pair(8);
        for i in 0..5 {
            s.send(rev(i)).unwrap();
        }
        for i in 0..5 {
            assert_eq!(c.try_recv(), Some(rev(i)));
        }
        assert_eq!(c.try_recv(), None);
    }

    #[test]
    fn client_to_server_fifo() {
        let (s, c, _, _) = pair(8);
        c.send(ClientMsg::Hello { version: 1 }).unwrap();
        c.send(ClientMsg::Hello { version: 2 }).unwrap();
        assert_eq!(s.try_recv(), Some(ClientMsg::Hello { version: 1 }));
        assert_eq!(s.try_recv(), Some(ClientMsg::Hello { version: 2 }));
        assert_eq!(s.try_recv(), None);
    }

    #[test]
    fn full_returns_err_without_blocking() {
        let (s, c, _, _) = pair(2);
        c.send(ClientMsg::Hello { version: 1 }).unwrap();
        c.send(ClientMsg::Hello { version: 1 }).unwrap();
        assert_eq!(
            c.send(ClientMsg::Hello { version: 1 }),
            Err(SendError::Full)
        );
        assert!(s.try_recv().is_some());
    }

    #[test]
    fn closed_peer_is_reported() {
        let (s, c, _, _) = pair(2);
        drop(s);
        assert_eq!(
            c.send(ClientMsg::Hello { version: 1 }),
            Err(SendError::Closed)
        );
    }

    #[test]
    fn wake_once_per_batch() {
        let (s, c, _, client_waker) = pair(8);
        s.send(rev(1)).unwrap();
        s.send(rev(2)).unwrap();
        s.send(rev(3)).unwrap();
        assert_eq!(client_waker.get(), 1);
        while c.try_recv().is_some() {}
        s.send(rev(4)).unwrap();
        assert_eq!(client_waker.get(), 2);
    }

    #[test]
    fn ui_to_core_wakes_server_side() {
        let (_s, c, server_waker, client_waker) = pair(8);
        c.send(ClientMsg::Hello { version: 1 }).unwrap();
        assert_eq!(server_waker.get(), 1);
        assert_eq!(client_waker.get(), 0);
    }

    #[test]
    fn no_message_is_stranded_across_threads() {
        let (s, c, _, _) = pair(1024);
        let producer = std::thread::spawn(move || {
            for i in 0..10_000 {
                while s.send(rev(i)).is_err() {
                    std::thread::yield_now();
                }
            }
        });
        let mut next = 0;
        while next < 10_000 {
            match c.try_recv() {
                Some(m) => {
                    assert_eq!(m, rev(next));
                    next += 1;
                }
                None => std::thread::yield_now(),
            }
        }
        producer.join().unwrap();
    }
}
