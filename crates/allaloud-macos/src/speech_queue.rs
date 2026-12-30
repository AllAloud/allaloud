//! Bounded speech queue. Keep at most one utterance in the native synthesizer.
use std::collections::VecDeque;

pub struct Utterance {
    pub text: String,
    pub voice: Option<String>,
    pub rate: i32,
    pub volume: u16,
    pub pitch: i32,
    pub interrupt: bool,
    pub mark: Option<u64>,
}

pub enum Message {
    Speak(Utterance),
    Control(i32),
}
#[derive(Default)]
pub struct Queue {
    messages: VecDeque<Message>,
    generation: u64,
    marks: VecDeque<u64>,
}
impl Queue {
    pub fn push(&mut self, message: Message) -> bool {
        if matches!(
            message,
            Message::Control(0)
                | Message::Speak(Utterance {
                    interrupt: true,
                    ..
                })
        ) {
            let Some(next) = self.generation.checked_add(1) else {
                return false;
            };
            self.generation = next;
            self.messages.clear();
            self.marks.clear();
        }
        // A pause/resume must reach the synthesizer even when the speech queue is full.
        // Only the latest pause/resume request matters, and never supersedes Stop.
        if matches!(message, Message::Control(1 | 2)) {
            self.messages
                .retain(|m| !matches!(m, Message::Control(1 | 2)));
            // Separate reserved control capacity; speech capacity stays 32.
        } else if self.messages.len() >= 32 {
            return false;
        }
        self.messages.push_back(message);
        true
    }
    pub fn pop_ready(&mut self, busy_or_paused: bool) -> Option<Message> {
        if !busy_or_paused
            || matches!(
                self.messages.front(),
                Some(Message::Speak(Utterance {
                    interrupt: true,
                    ..
                }))
            )
        {
            return self.messages.pop_front();
        }
        // Controls may bypass queued speech but keep their relative ordering.
        let index = self
            .messages
            .iter()
            .position(|m| matches!(m, Message::Control(_)))?;
        self.messages.remove(index)
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    // The generation belongs to the dispatched utterance, not the moment a
    // delegate callback arrives. A stop/interrupt wins immediately at admission.
    pub fn report_mark(&mut self, generation: u64, mark: u64) -> bool {
        if generation != self.generation {
            return true; // deliberately discarded stale callback
        }
        if self.marks.len() >= 64 {
            return false; // explicit worker fault, never silently overwrite a mark
        }
        self.marks.push_back(mark);
        true
    }
    pub fn take_mark(&mut self) -> Option<u64> {
        self.marks.pop_front()
    }
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn speak(text: &str, interrupt: bool, mark: Option<u64>) -> Message {
        Message::Speak(Utterance {
            text: text.into(),
            voice: None,
            rate: 3,
            volume: 90,
            pitch: 4,
            interrupt,
            mark,
        })
    }
    #[test]
    fn interruption_flushes_and_stop_cannot_be_starved() {
        let mut queue = Queue::default();
        for _ in 0..32 {
            assert!(queue.push(speak("old", false, None)));
        }
        assert!(!queue.push(speak("overflow", false, None)));
        assert!(queue.push(speak("new", true, Some(7))));
        assert!(
            matches!(queue.pop_ready(true), Some(Message::Speak(Utterance { text, rate: 3, volume: 90, pitch: 4, mark: Some(7), .. })) if text == "new")
        );
        assert!(queue.is_empty());
        for _ in 0..32 {
            assert!(queue.push(speak("old", false, None)));
        }
        assert!(queue.push(Message::Control(0)));
        assert!(matches!(queue.pop_ready(true), Some(Message::Control(0))));
        assert!(queue.is_empty());
    }
    #[test]
    fn native_busy_does_not_drain_speech_and_controls_bypass_backlog() {
        let mut queue = Queue::default();
        for i in 0..32 {
            assert!(queue.push(speak("line", false, Some(i))));
        }
        assert!(queue.pop_ready(true).is_none());
        assert!(queue.push(Message::Control(1)));
        assert!(matches!(queue.pop_ready(true), Some(Message::Control(1))));
        assert!(queue.pop_ready(true).is_none());
        assert!(queue.push(Message::Control(2)));
        assert!(matches!(queue.pop_ready(true), Some(Message::Control(2))));
        for i in 0..32 {
            assert!(
                matches!(queue.pop_ready(false), Some(Message::Speak(Utterance { mark: Some(m), .. })) if m == i)
            );
        }
        assert!(queue.is_empty());
    }
    #[test]
    fn admitted_interrupt_and_stop_retire_even_not_yet_delivered_marks() {
        let mut queue = Queue::default();
        assert!(queue.push(speak("first", true, Some(1))));
        let old = queue.generation();
        assert!(queue.report_mark(old, 1));
        assert!(queue.push(speak("second", true, Some(2))));
        assert!(queue.report_mark(old, 1));
        assert_eq!(queue.take_mark(), None);
        let current = queue.generation();
        assert!(queue.report_mark(current, 2));
        assert!(queue.report_mark(current, 3));
        assert_eq!(queue.take_mark(), Some(2));
        assert_eq!(queue.take_mark(), Some(3));
        assert!(queue.push(Message::Control(0)));
        assert!(queue.report_mark(current, 4));
        assert_eq!(queue.take_mark(), None);
    }
    #[test]
    fn mark_overflow_is_an_explicit_fault_and_voice_is_captured_per_message() {
        let mut queue = Queue::default();
        let message = speak("sample", false, None);
        let Message::Speak(mut utterance) = message else {
            assert!(matches!(message, Message::Speak(_)));
            return;
        };
        utterance.voice = Some("test.voice".into());
        assert!(queue.push(Message::Speak(utterance)));
        assert!(
            matches!(queue.pop_ready(false), Some(Message::Speak(Utterance { voice: Some(id), .. })) if id == "test.voice")
        );
        for mark in 0..64 {
            assert!(queue.report_mark(queue.generation(), mark));
        }
        assert!(!queue.report_mark(queue.generation(), 64));
        for mark in 0..64 {
            assert_eq!(queue.take_mark(), Some(mark));
        }
        assert_eq!(queue.take_mark(), None);
    }
    #[test]
    fn paused_queue_can_be_replaced_by_interrupt() {
        let mut queue = Queue::default();
        assert!(queue.push(speak("old", false, Some(1))));
        assert!(queue.push(Message::Control(1)));
        assert!(queue.push(Message::Control(2)));
        assert!(matches!(queue.pop_ready(true), Some(Message::Control(2))));
        assert!(queue.push(speak("interrupt", true, Some(2))));
        assert!(matches!(
            queue.pop_ready(true),
            Some(Message::Speak(Utterance { mark: Some(2), .. }))
        ));
        assert!(queue.is_empty());
    }
}
