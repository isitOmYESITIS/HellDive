//! Zero-JSON in-process message bus between the Rust brain and Tauri v2 GUI.
//!
//! External WebSocket / CLI clients serialize the exact same [`ClientEvent`]
//! and [`BrainEvent`] types; in-process callers avoid JSON encoding overhead.

use tokio::sync::{broadcast, mpsc};

use crate::media::MediaFrame;
use crate::session::{BrainEvent, ClientEvent};

/// Item transported over the in-process bus (control event or binary media frame).
#[derive(Debug, Clone, PartialEq)]
pub enum BusMessage<E> {
    Event(E),
    Media(MediaFrame),
}

/// Client-side handle (e.g. Tauri desktop shell) talking to the brain.
pub struct ClientBusHandle {
    to_brain: mpsc::Sender<BusMessage<ClientEvent>>,
    from_brain: broadcast::Receiver<BusMessage<BrainEvent>>,
    broadcast_tx: broadcast::Sender<BusMessage<BrainEvent>>,
}

impl ClientBusHandle {
    /// Sends a control event to the brain.
    pub async fn send_event(
        &self,
        event: ClientEvent,
    ) -> Result<(), Box<mpsc::error::SendError<BusMessage<ClientEvent>>>> {
        self.to_brain
            .send(BusMessage::Event(event))
            .await
            .map_err(Box::new)
    }

    /// Sends a binary media frame (screen/audio) to the brain.
    pub async fn send_media(
        &self,
        frame: MediaFrame,
    ) -> Result<(), Box<mpsc::error::SendError<BusMessage<ClientEvent>>>> {
        self.to_brain
            .send(BusMessage::Media(frame))
            .await
            .map_err(Box::new)
    }

    /// Receives the next event or voice frame broadcast by the brain.
    pub async fn recv(&mut self) -> Result<BusMessage<BrainEvent>, broadcast::error::RecvError> {
        self.from_brain.recv().await
    }

    /// Creates an additional subscriber (e.g. overlay window alongside popover).
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<BusMessage<BrainEvent>> {
        self.broadcast_tx.subscribe()
    }
}

/// Brain-side handle consuming client messages and broadcasting responses.
pub struct BrainBusHandle {
    from_client: mpsc::Receiver<BusMessage<ClientEvent>>,
    to_client: broadcast::Sender<BusMessage<BrainEvent>>,
}

impl BrainBusHandle {
    /// Receives the next client event or media frame, or `None` when closed.
    pub async fn recv(&mut self) -> Option<BusMessage<ClientEvent>> {
        self.from_client.recv().await
    }

    /// Broadcasts a [`BrainEvent`] to all subscribed UI windows.
    #[must_use]
    pub fn publish_event(&self, event: BrainEvent) -> usize {
        self.to_client.send(BusMessage::Event(event)).unwrap_or(0)
    }

    /// Broadcasts a [`MediaFrame`] (e.g. `voice_out`) to subscribers.
    #[must_use]
    pub fn publish_media(&self, frame: MediaFrame) -> usize {
        self.to_client.send(BusMessage::Media(frame)).unwrap_or(0)
    }
}

/// Constructs a paired in-process bus with bounded backpressure.
pub struct InProcessBus;

impl InProcessBus {
    /// Creates a connected `(ClientBusHandle, BrainBusHandle)` pair.
    #[must_use]
    pub fn pair(capacity: usize) -> (ClientBusHandle, BrainBusHandle) {
        let cap = capacity.max(1);
        let (to_brain, from_client) = mpsc::channel(cap);
        let (to_client, from_brain) = broadcast::channel(cap);
        let client = ClientBusHandle {
            to_brain,
            from_brain,
            broadcast_tx: to_client.clone(),
        };
        let brain = BrainBusHandle {
            from_client,
            to_client,
        };
        (client, brain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::SayEvent;
    use crate::media::{MediaHeader, MediaKind};
    use crate::session::SessionCreate;

    #[tokio::test]
    async fn in_process_bus_round_trips_events_and_media_with_fanout() {
        let (mut client, mut brain) = InProcessBus::pair(8);
        let mut overlay = client.subscribe();

        client
            .send_event(ClientEvent::SessionCreate(SessionCreate::default()))
            .await
            .unwrap();
        let frame = MediaFrame::new(
            MediaHeader::new(MediaKind::AudioIn, 1.5, 7).unwrap(),
            vec![1, 2, 3, 4],
        );
        client.send_media(frame.clone()).await.unwrap();

        assert!(matches!(
            brain.recv().await,
            Some(BusMessage::Event(ClientEvent::SessionCreate(_)))
        ));
        assert_eq!(brain.recv().await, Some(BusMessage::Media(frame)));

        let reply = BrainEvent::Say(SayEvent {
            text: "Ready".to_owned(),
        });
        assert_eq!(brain.publish_event(reply.clone()), 2);
        assert_eq!(
            client.recv().await.unwrap(),
            BusMessage::Event(reply.clone())
        );
        assert_eq!(overlay.recv().await.unwrap(), BusMessage::Event(reply));
    }
}
