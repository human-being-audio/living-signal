//! Pass ownership to or from the audio thread. There is one writer and
//! one reader. Construct and tear down the pair outside the callback.
//! The last end frees the ring and any messages that remain.

use std::sync::mpsc::{TryRecvError, TrySendError};

use rtrb::{Consumer, Producer, PushError, RingBuffer};

/// The sole writer. Keep the size visible at both ends of each link.
pub struct Sender<T, const N: usize>(Producer<T>);

/// The sole reader.
pub struct Receiver<T, const N: usize>(Consumer<T>);

/// Preallocate room for N messages. N must be positive.
#[must_use]
pub fn channel<T, const N: usize>() -> (Sender<T, N>, Receiver<T, N>) {
    const { assert!(N > 0) }
    let (writer, reader) = RingBuffer::new(N);
    (Sender(writer), Receiver(reader))
}

impl<T, const N: usize> Sender<T, N> {
    /// Publish the message once it is in its slot.
    ///
    /// # Errors
    /// Gives the message back if full or disconnected.
    pub fn try_send(&mut self, message: T) -> Result<(), TrySendError<T>> {
        if self.0.is_abandoned() {
            return Err(TrySendError::Disconnected(message));
        }
        self.0
            .push(message)
            .map_err(|PushError::Full(work)| TrySendError::Full(work))
    }
}

impl<T, const N: usize> Receiver<T, N> {
    /// Take the oldest message.
    ///
    /// # Errors
    /// Gives empty or disconnected only after draining the last message.
    pub fn try_recv(&mut self) -> Result<T, TryRecvError> {
        // Observe the close before checking what the writer left. If it
        // closed after our check, one more empty read is harmless.
        let closed = self.0.is_abandoned();
        self.0.pop().map_err(|_| {
            if closed {
                TryRecvError::Disconnected
            } else {
                TryRecvError::Empty
            }
        })
    }
}

impl<T, const N: usize> std::fmt::Debug for Sender<T, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sender")
            .field("capacity", &N)
            .finish_non_exhaustive()
    }
}

impl<T, const N: usize> std::fmt::Debug for Receiver<T, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Receiver")
            .field("capacity", &N)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
