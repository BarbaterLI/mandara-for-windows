//! One sender list per host, fanned out the same way: an event reaches
//! every receiver that is still listening, and the ones that are gone are
//! dropped.
pub(crate) fn push<T: Copy>(
    subscribers: &std::sync::Mutex<Vec<std::sync::mpsc::Sender<T>>>,
    event: T,
) {
    if let Ok(mut list) = subscribers.lock() {
        list.retain(|sender| sender.send(event).is_ok());
    }
}
