//! A galaxy server: one running instance is one galaxy.
//!
//! It accepts players over WebSocket (one JSON message per text frame; the native game and the
//! browser speak it alike), tells each who else is aboard and where they walk, and remembers, in `data/<galaxy id>.json`, where each one stands aboard
//! Everlasting Encounter and which quests they have done.
//!
//!     everfold-server [--host 0.0.0.0] [--port 7777] [--galaxy-id milky-0] [--seed 1234] [--data data]
//!                [--bots 72]
//!
//! What whoever runs it may set is in `data/server.properties`, written the first time: the smallest
//! voxel, how much may be built, the port, the bots (the options go before).
//!
//! It runs its own bots (72 by default, `--bots 0` for none): players that play by themselves,
//! connecting to it over its WebSocket like anyone else and held to the same rules (`mmo-bots`).
//!
//! Deployed, it listens on the loopback only (`--host 127.0.0.1`), behind Apache, which carries
//! `wss://<host>/everfold/play/ws` to it (docs/deploy.md).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use mmo_protocol::{ClientMessage, ServerMessage, decode, encode};
use mmo_server::aboard::{self, Arrival, To, Told};
use mmo_server::galaxy::Galaxy;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, broadcast};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// News from no connection: told to everyone, whoever caused it (presences start at 1).
const EVERYONE: u64 = 0;

struct Options {
    host: String,
    /// Given, or as `server.properties` says.
    port: Option<u16>,
    galaxy_id: String,
    seed: u64,
    data: PathBuf,
    bots: Option<usize>,
}

fn options() -> Result<Options> {
    let mut options = Options {
        host: "0.0.0.0".into(),
        port: None,
        galaxy_id: "galaxy-0".into(),
        seed: 0x5EED_0001,
        data: PathBuf::from("data"),
        bots: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--host" => options.host = value()?,
            "--port" => options.port = Some(value()?.parse()?),
            "--galaxy-id" => options.galaxy_id = value()?,
            "--seed" => options.seed = value()?.parse()?,
            "--data" => options.data = value()?.into(),
            "--bots" => options.bots = Some(value()?.parse()?),
            other => anyhow::bail!("unknown option {other}"),
        }
    }
    Ok(options)
}

#[tokio::main]
async fn main() -> Result<()> {
    let options = options()?;
    let galaxy = Galaxy::load_or_create(&options.data, &options.galaxy_id, options.seed)?;
    let port = options.port.unwrap_or(galaxy.properties().port);
    let bots = options.bots.unwrap_or(galaxy.properties().bots);
    println!(
        "galaxy {} ({}), {} player(s) known",
        galaxy.info.name,
        galaxy.info.id,
        galaxy.player_count()
    );
    let galaxy = Arc::new(Mutex::new(galaxy));
    // What is passed on to everyone connected (changes to the station, who comes, moves and
    // goes): from which connection, and the message.
    let (news, _) = broadcast::channel::<News>(4096);

    // Saved every few seconds when something changed, and once more on Ctrl+C.
    let (saver, trade) = (galaxy.clone(), news.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            let mut galaxy = saver.lock().await;
            if let Some(sold) = galaxy.tick_market() {
                trade.send((EVERYONE, sold)).ok();
            }
            if let Err(error) = galaxy.save_if_dirty() {
                eprintln!("saving the galaxy failed: {error:#}");
            }
        }
    });

    // The logic of every grid, ten ticks a second.
    let ticker = (galaxy.clone(), news.clone());
    tokio::spawn(async move {
        let (galaxy, news) = ticker;
        let mut tick =
            tokio::time::interval(Duration::from_secs_f64(1.0 / mmo_protocol::logic::RATE));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let mut galaxy = galaxy.lock().await;
            for told in aboard::tick(&mut galaxy) {
                news.send((EVERYONE, told)).ok();
            }
        }
    });

    let listener = TcpListener::bind((options.host.as_str(), port))
        .await
        .with_context(|| format!("listening on {}:{}", options.host, port))?;
    println!("listening on {}:{} (WebSocket)", options.host, port);
    if bots > 0 {
        println!("{} bot(s) coming aboard", bots);
        let url = format!("ws://127.0.0.1:{port}/ws");
        tokio::spawn(mmo_bots::fleet(url, bots));
    }

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, address) = accepted?;
                spawn_connection(stream, address, galaxy.clone(), news.clone());
            }
            _ = tokio::signal::ctrl_c() => {
                galaxy.lock().await.save()?;
                println!("saved, stopping");
                return Ok(());
            }
        }
    }
}

fn spawn_connection(
    stream: TcpStream,
    address: SocketAddr,
    galaxy: Arc<Mutex<Galaxy>>,
    news: broadcast::Sender<News>,
) {
    tokio::spawn(async move {
        if let Err(error) = serve(stream, address, galaxy, news).await {
            println!("{address}: {error:#}");
        }
    });
}

/// A message for everyone connected but the one it comes from (by its presence number).
type News = (u64, ServerMessage);

/// One player's connection: a WebSocket, whatever path it was asked on (Apache forwards `/ws`).
async fn serve(
    stream: TcpStream,
    address: SocketAddr,
    galaxy: Arc<Mutex<Galaxy>>,
    news: broadcast::Sender<News>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let socket = tokio::time::timeout(
        Duration::from_secs(10),
        // (Its buffer is cleared at each read: the library's 128 KB took a fifth of the server.)
        tokio_tungstenite::accept_async_with_config(
            stream,
            Some(WebSocketConfig::default().read_buffer_size(4096)),
        ),
    )
    .await
    .context("no WebSocket handshake in time")?
    .context("not a WebSocket")?;
    let (mut write, mut read) = socket.split();

    // The first text frame says who is there.
    let hello = loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), read.next())
            .await
            .context("no hello in time")?
            .context("closed before hello")??;
        if let Message::Text(text) = frame {
            break text;
        }
    };
    let (name, bot) = match decode::<ClientMessage>(&hello)? {
        ClientMessage::Hello {
            protocol,
            name,
            bot,
        } => {
            let refusal = aboard::refusal(&*galaxy.lock().await, protocol, &name, bot);
            if let Some(reason) = refusal {
                write
                    .send(Message::text(encode(&ServerMessage::Rejected { reason })))
                    .await?;
                return Ok(());
            }
            (name, bot)
        }
        other => anyhow::bail!("expected hello, got {other:?}"),
    };

    // Coming aboard, under the galaxy's lock: what is heard from now on is what happens after
    // the welcome and the list of who is there, so nothing is missed or told twice.
    let from = address.to_string();
    let (mut heard, arrival) = {
        let mut galaxy = galaxy.lock().await;
        let heard = news.subscribe();
        let mut arrival = aboard::come(&mut galaxy, &name, bot, &from);
        tell(&news, arrival.presence, std::mem::take(&mut arrival.told));
        (heard, arrival)
    };
    let presence = arrival.presence;
    let result = play(
        &mut write, &mut read, &mut heard, arrival, bot, &name, &from, &galaxy, &news,
    )
    .await;
    // However the connection ended, the others see them go.
    {
        let mut galaxy = galaxy.lock().await;
        let told = aboard::go(&mut galaxy, presence, &name);
        tell(&news, presence, told);
    }
    println!("{address}: {name} disconnected");
    result
}

/// Passes on what others are to hear, and gives back what is for them alone.
fn tell(news: &broadcast::Sender<News>, presence: u64, told: Told) -> Vec<ServerMessage> {
    let mut own = Vec::new();
    for (to, message) in told {
        match to {
            To::Them => own.push(message),
            To::Others => {
                news.send((presence, message)).ok();
            }
            To::Everyone => {
                news.send((EVERYONE, message)).ok();
            }
        }
    }
    own
}

/// The connection once aboard: what the player says, and what others do, passed on.
#[allow(clippy::too_many_arguments)]
async fn play(
    write: &mut (impl SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    read: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
    heard: &mut broadcast::Receiver<News>,
    arrival: Arrival,
    bot: bool,
    name: &str,
    from: &str,
    galaxy: &Mutex<Galaxy>,
    news: &broadcast::Sender<News>,
) -> Result<()> {
    let presence = arrival.presence;
    write
        .send(Message::text(encode(&ServerMessage::Welcome(Box::new(
            arrival.welcome,
        )))))
        .await?;
    for message in arrival.others {
        write.send(Message::text(encode(&message))).await?;
    }

    // What there is to tell them alone (a new friend, a sale) comes while they do nothing too.
    let mut told_alone = tokio::time::interval(Duration::from_secs(1));
    told_alone.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let frame = tokio::select! {
            frame = read.next() => frame,
            _ = told_alone.tick(), if !bot => {
                let told = galaxy.lock().await.take_told(name);
                for message in told {
                    write.send(Message::text(encode(&message))).await?;
                }
                continue;
            }
            message = heard.recv() => {
                match message {
                    // The bots do not look at how others move, nor at what they lay: with many of
                    // them, that is most of what there is to say.
                    Ok((_, message)) if bot && !aboard::told_to_bots(&message) => {}
                    Ok((from, message)) if from != presence => {
                        write.send(Message::text(encode(&message))).await?;
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
                continue;
            }
        };
        let Some(frame) = frame else {
            break;
        };
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue,
        };
        let own = match decode::<ClientMessage>(&text) {
            Ok(message) => {
                let mut galaxy = galaxy.lock().await;
                let told = aboard::hear(&mut galaxy, presence, name, bot, from, message);
                tell(news, presence, told)
            }
            Err(error) => {
                println!("{from}: unreadable message: {error}");
                continue;
            }
        };
        for message in own {
            write.send(Message::text(encode(&message))).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmo_protocol::{PROTOCOL_VERSION, Place};

    type Client = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

    async fn connect(port: u16, name: &str) -> Client {
        let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws"))
            .await
            .unwrap();
        let hello = ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            name: name.into(),
            bot: false,
        };
        socket.send(Message::text(encode(&hello))).await.unwrap();
        socket
    }

    async fn next(socket: &mut Client) -> ServerMessage {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
                .await
                .expect("a message in time")
                .unwrap()
                .unwrap();
            if let Message::Text(text) = frame {
                return decode(&text).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn one_who_does_nothing_hears_of_a_new_friend() {
        let dir = std::env::temp_dir().join(format!("mmo-befriended-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let galaxy = Arc::new(Mutex::new(Galaxy::load_or_create(&dir, "test", 1).unwrap()));
        let (news, _) = broadcast::channel::<News>(64);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, address)) = listener.accept().await {
                spawn_connection(stream, address, galaxy.clone(), news.clone());
            }
        });
        let mut idle = connect(port, "Idle").await;
        assert!(matches!(next(&mut idle).await, ServerMessage::Welcome(_)));
        let mut other = connect(port, "Other").await;
        assert!(matches!(next(&mut other).await, ServerMessage::Welcome(_)));
        let friend = ClientMessage::Friend {
            name: "Idle".into(),
            kept: true,
        };
        other.send(Message::text(encode(&friend))).await.unwrap();
        loop {
            if let ServerMessage::Befriended { by } = next(&mut idle).await {
                assert_eq!(by, "Other");
                break;
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn players_see_each_other_come_walk_and_go() {
        let dir = std::env::temp_dir().join(format!("mmo-presence-{}", std::process::id()));
        let galaxy = Arc::new(Mutex::new(Galaxy::load_or_create(&dir, "test", 1).unwrap()));
        let (news, _) = broadcast::channel::<News>(64);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (g, n) = (galaxy.clone(), news.clone());
        tokio::spawn(async move {
            loop {
                let (stream, address) = listener.accept().await.unwrap();
                spawn_connection(stream, address, g.clone(), n.clone());
            }
        });

        let mut alpha = connect(port, "Alpha").await;
        assert!(matches!(next(&mut alpha).await, ServerMessage::Welcome(_)));
        let place = Place {
            position: [5.0, 0.0, -78.0],
            heading: 1.0,
            frame: mmo_protocol::nav::Frame::Station,
            drift: None,
        };
        alpha
            .send(Message::text(encode(&ClientMessage::Moved { place })))
            .await
            .unwrap();
        // Alpha's move is taken before Beta comes (the server reads in order; give it a moment).
        tokio::time::sleep(Duration::from_millis(100)).await;

        let mut beta = connect(port, "Beta").await;
        assert!(matches!(next(&mut beta).await, ServerMessage::Welcome(_)));
        let alpha_presence = match next(&mut beta).await {
            ServerMessage::Joined {
                presence,
                name,
                place: Some(p),
                ..
            } if name == "Alpha" && p == place => presence,
            other => panic!("expected Alpha where they stood, got {other:?}"),
        };
        let beta_presence = match next(&mut alpha).await {
            ServerMessage::Joined {
                presence,
                name,
                place: None,
                ..
            } if name == "Beta" => presence,
            other => panic!("expected Beta arriving, got {other:?}"),
        };
        // Then Beta's ship, out on its pad.
        assert!(
            matches!(next(&mut alpha).await, ServerMessage::ShipAdded { ship } if ship.owner == "Beta")
        );

        let moved = Place {
            position: [6.0, 0.0, -79.0],
            heading: 2.0,
            frame: mmo_protocol::nav::Frame::Station,
            drift: None,
        };
        beta.send(Message::text(encode(&ClientMessage::Moved {
            place: moved,
        })))
        .await
        .unwrap();
        assert_eq!(
            next(&mut alpha).await,
            ServerMessage::Walked {
                presence: beta_presence,
                place: moved
            }
        );

        alpha.close(None).await.unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::Left {
                presence: alpha_presence
            }
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_ship_is_seen_flown_by_one_and_left_on_going() {
        let dir = std::env::temp_dir().join(format!("mmo-ships-{}", std::process::id()));
        let galaxy = Arc::new(Mutex::new(Galaxy::load_or_create(&dir, "test", 1).unwrap()));
        let (news, _) = broadcast::channel::<News>(64);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (g, n) = (galaxy.clone(), news.clone());
        tokio::spawn(async move {
            loop {
                let (stream, address) = listener.accept().await.unwrap();
                spawn_connection(stream, address, g.clone(), n.clone());
            }
        });
        let send = |message: ClientMessage| Message::text(encode(&message));

        let mut alpha = connect(port, "Alpha").await;
        assert!(matches!(next(&mut alpha).await, ServerMessage::Welcome(_)));
        let mut beta = connect(port, "Beta").await;
        assert!(matches!(next(&mut beta).await, ServerMessage::Welcome(_)));
        assert!(matches!(
            next(&mut beta).await,
            ServerMessage::Joined { .. }
        ));
        assert!(matches!(
            next(&mut alpha).await,
            ServerMessage::Joined { .. }
        ));
        assert!(matches!(
            next(&mut alpha).await,
            ServerMessage::ShipAdded { .. }
        ));

        // Started by where one arrives, within Alpha's reach.
        let place = mmo_protocol::ShipPlace {
            position: [6.125, 0.875, -80.125],
            rotation: [0.0, 0.0, 0.0, 1.0],
            frame: mmo_protocol::nav::Frame::Station,
        };
        alpha
            .send(send(ClientMessage::NewShip {
                place,
                drone: false,
            }))
            .await
            .unwrap();
        // Told to both, the builder too.
        let id = match next(&mut alpha).await {
            ServerMessage::ShipAdded { ship } if ship.owner == "Alpha" => ship.id,
            other => panic!("expected the new ship, got {other:?}"),
        };
        assert!(
            matches!(next(&mut beta).await, ServerMessage::ShipAdded { ship } if ship.id == id)
        );

        alpha
            .send(send(ClientMessage::Pilot { ship: Some(id) }))
            .await
            .unwrap();
        let piloted = ServerMessage::Piloted {
            ship: id,
            pilot: Some("Alpha".into()),
        };
        assert_eq!(next(&mut alpha).await, piloted);
        assert_eq!(next(&mut beta).await, piloted);
        // Beta asks too: told it is Alpha's, by itself and to Alpha alike.
        beta.send(send(ClientMessage::Pilot { ship: Some(id) }))
            .await
            .unwrap();
        assert_eq!(next(&mut beta).await, piloted);
        assert_eq!(next(&mut alpha).await, piloted);

        let moved = mmo_protocol::ShipPlace {
            position: [6.0, 12.0, -84.0],
            ..place
        };
        alpha
            .send(send(ClientMessage::ShipMoved {
                ship: id,
                place: moved,
            }))
            .await
            .unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::ShipMoved {
                ship: id,
                place: moved
            }
        );

        // Gone, Alpha leaves the controls, and their starter is stowed.
        alpha.close(None).await.unwrap();
        assert_eq!(
            next(&mut beta).await,
            ServerMessage::Piloted {
                ship: id,
                pilot: None
            }
        );
        assert!(matches!(next(&mut beta).await, ServerMessage::Left { .. }));
        assert!(matches!(next(&mut beta).await, ServerMessage::ShipRemoved { ship } if ship != id));
        std::fs::remove_dir_all(&dir).ok();
    }
}
