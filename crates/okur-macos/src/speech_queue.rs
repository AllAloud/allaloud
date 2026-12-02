//! Bounded speech queue. Interrupt/stop discard obsolete queued utterances.
use std::collections::VecDeque;

pub(crate) enum Message {
    Speak(String, i32, u16, bool),
    Control(i32),
}
#[derive(Default)]
pub(crate) struct Queue {
    messages: VecDeque<Message>,
}
impl Queue {
    pub fn push(&mut self, message: Message) -> bool {
        if matches!(message, Message::Control(0) | Message::Speak(_, _, _, true)) {
            self.messages.clear();
        }
        if self.messages.len() >= 32 {
            return false;
        }
        self.messages.push_back(message);
        true
    }
    pub fn pop(&mut self) -> Option<Message> {
        self.messages.pop_front()
    }
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interruption_flushes_and_stop_cannot_be_starved() {
        let mut queue = Queue::default();
        for _ in 0..32 {
            assert!(queue.push(Message::Speak("old".into(), 0, 100, false)));
        }
        assert!(!queue.push(Message::Speak("overflow".into(), 0, 100, false)));
        assert!(queue.push(Message::Speak("new".into(), 3, 90, true)));
        assert!(matches!(queue.pop(), Some(Message::Speak(text, 3, 90, true)) if text == "new"));
        assert!(queue.is_empty());
        for _ in 0..32 {
            assert!(queue.push(Message::Control(1)));
        }
        assert!(queue.push(Message::Control(0)));
        assert!(matches!(queue.pop(), Some(Message::Control(0))));
        assert!(queue.is_empty());
    }
}
