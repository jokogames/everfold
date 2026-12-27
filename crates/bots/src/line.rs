//! What a bot hears the galaxy by and speaks to it by: a server's WebSocket (`online`), or, when
//! the galaxy is in the same program, two queues. And the clock it goes by.

use std::future::Future;

use anyhow::Result;
use mmo_protocol::{ClientMessage, ServerMessage};

/// A bot's end of its connection.
pub trait Line {
    fn say(&mut self, message: ClientMessage) -> impl Future<Output = Result<()>> + Send;
    /// The next thing heard; none when the galaxy is gone. Can be given up and asked again:
    /// nothing is lost.
    fn hear(&mut self) -> impl Future<Output = Option<Result<ServerMessage>>> + Send;
    fn hang_up(&mut self) -> impl Future<Output = ()> + Send;
}

/// Where a bot comes in, each time it comes.
pub trait Door {
    type Line: Line;
    fn open(&self) -> impl Future<Output = Result<Self::Line>> + Send;
}

#[cfg(feature = "online")]
pub use online::Url;

#[cfg(feature = "online")]
mod online {
    use anyhow::{Context, Result};
    use futures_util::{SinkExt, StreamExt};
    use mmo_protocol::{ClientMessage, ServerMessage, decode, encode};
    use tokio::net::TcpStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
    use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

    use super::{Door, Line};

    /// A server's address: `ws://host:port/ws`.
    pub struct Url(pub String);

    pub struct Socket(WebSocketStream<MaybeTlsStream<TcpStream>>);

    impl Door for Url {
        type Line = Socket;

        async fn open(&self) -> Result<Socket> {
            let config = WebSocketConfig::default().read_buffer_size(4096);
            let (socket, _) =
                tokio_tungstenite::connect_async_with_config(&self.0, Some(config), false)
                    .await
                    .with_context(|| format!("connecting to {}", self.0))?;
            Ok(Socket(socket))
        }
    }

    impl Line for Socket {
        async fn say(&mut self, message: ClientMessage) -> Result<()> {
            Ok(self.0.send(Message::text(encode(&message))).await?)
        }

        async fn hear(&mut self) -> Option<Result<ServerMessage>> {
            loop {
                match self.0.next().await? {
                    Ok(Message::Text(text)) => match decode(&text) {
                        Ok(message) => return Some(Ok(message)),
                        Err(error) => println!("a bot heard something unreadable: {error}"),
                    },
                    Ok(_) => {}
                    Err(error) => return Some(Err(error.into())),
                }
            }
        }

        async fn hang_up(&mut self) {
            self.0.send(Message::Close(None)).await.ok();
        }
    }
}

/// Bots in the same program as the galaxy, which has them live a little at a time.
pub mod here {
    use std::pin::Pin;
    use std::task::{Context, Waker};

    use anyhow::{Result, anyhow};
    use mmo_protocol::{ClientMessage, ServerMessage};
    use tokio::sync::mpsc::{
        UnboundedReceiver, UnboundedSender, error::TryRecvError, unbounded_channel,
    };

    use super::{Door, Line};

    /// The bot has hung up.
    pub struct Gone;

    /// The galaxy's end of a bot's connection.
    pub struct Caller {
        said: UnboundedReceiver<ClientMessage>,
        heard: UnboundedSender<ServerMessage>,
    }

    impl Caller {
        /// What it says next, if anything; an error once it has gone.
        pub fn listen(&mut self) -> Result<Option<ClientMessage>, Gone> {
            match self.said.try_recv() {
                Ok(message) => Ok(Some(message)),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(Gone),
            }
        }

        pub fn tell(&self, message: ServerMessage) {
            self.heard.send(message).ok();
        }
    }

    /// The bot's end.
    pub struct Queues {
        said: Option<UnboundedSender<ClientMessage>>,
        heard: UnboundedReceiver<ServerMessage>,
    }

    impl Line for Queues {
        async fn say(&mut self, message: ClientMessage) -> Result<()> {
            self.said
                .as_ref()
                .and_then(|said| said.send(message).ok())
                .ok_or_else(|| anyhow!("the galaxy is gone"))
        }

        async fn hear(&mut self) -> Option<Result<ServerMessage>> {
            self.heard.recv().await.map(Ok)
        }

        async fn hang_up(&mut self) {
            self.said = None;
        }
    }

    struct Hatch(UnboundedSender<Caller>);

    impl Door for Hatch {
        type Line = Queues;

        async fn open(&self) -> Result<Queues> {
            let (said, from_bot) = unbounded_channel();
            let (to_bot, heard) = unbounded_channel();
            let caller = Caller {
                said: from_bot,
                heard: to_bot,
            };
            self.0
                .send(caller)
                .map_err(|_| anyhow!("the galaxy is gone"))?;
            Ok(Queues {
                said: Some(said),
                heard,
            })
        }
    }

    type Life = Pin<Box<dyn Future<Output = ()> + Send>>;

    /// So many bots, living as long as this is kept and as fast as [`Crew::live`] is called.
    pub struct Crew {
        lives: Vec<Life>,
        door: UnboundedReceiver<Caller>,
    }

    impl Crew {
        pub fn new(count: usize) -> Self {
            let (hatch, door) = unbounded_channel();
            let lives = (0..count)
                .map(|index| -> Life { Box::pin(crate::live(Hatch(hatch.clone()), index, count)) })
                .collect();
            Self { lives, door }
        }

        /// Has each bot do what it has to do now. Nothing wakes them: they are asked each time.
        pub fn live(&mut self) {
            let mut context = Context::from_waker(Waker::noop());
            for life in &mut self.lives {
                // (A life never ends.)
                let _ = life.as_mut().poll(&mut context);
            }
        }

        /// The next bot at the door, if there is one.
        pub fn caller(&mut self) -> Option<Caller> {
            self.door.try_recv().ok()
        }
    }
}

/// The runtime's clock on a server.
#[cfg(feature = "online")]
pub mod clock {
    pub use tokio::time::{Instant, sleep_until, timeout_at};
}

/// A clock for bots that nothing wakes, asked again and again ([`here::Crew::live`]).
#[cfg(not(feature = "online"))]
pub mod clock {
    use std::future::{Future, poll_fn};
    use std::task::Poll;

    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::Instant;
    #[cfg(target_arch = "wasm32")]
    pub use web_time::Instant;

    pub fn sleep_until(when: Instant) -> impl Future<Output = ()> + Send {
        poll_fn(move |_| {
            if Instant::now() >= when {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    /// It was not done in time.
    pub struct Late;

    pub async fn timeout_at<T>(when: Instant, what: impl Future<Output = T>) -> Result<T, Late> {
        tokio::select! {
            biased;
            done = what => Ok(done),
            () = sleep_until(when) => Err(Late),
        }
    }
}
