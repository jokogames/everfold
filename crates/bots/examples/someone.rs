//! Players who only stand where they last were, to try what one player sees of another (they are
//! no bots for the server): `someone --server ws://127.0.0.1:7777/ws Ada Lin`. The first one
//! makes a friend of everyone who comes.

use anyhow::Result;
use mmo_bots::line::{Door, Line, Url};
use mmo_protocol::{ClientMessage, PROTOCOL_VERSION, ServerMessage};

#[tokio::main]
async fn main() -> Result<()> {
    let mut url = format!("ws://127.0.0.1:{}/ws", mmo_protocol::DEFAULT_PORT);
    let mut names = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--server" {
            url = args.next().unwrap_or(url);
        } else {
            names.push(arg);
        }
    }
    let all = names.into_iter().enumerate().map(|(k, name)| {
        let door = Url(url.clone());
        tokio::spawn(async move {
            if let Err(error) = stand(door, &name, k == 0).await {
                println!("{name}: {error:#}");
            }
        })
    });
    for one in all.collect::<Vec<_>>() {
        one.await?;
    }
    Ok(())
}

async fn stand(door: Url, name: &str, friendly: bool) -> Result<()> {
    let mut line = door.open().await?;
    line.say(ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: name.to_string(),
        bot: false,
    })
    .await?;
    while let Some(heard) = line.hear().await {
        match heard? {
            ServerMessage::Welcome(welcome) => {
                println!("{name}: there, at {:?}", welcome.place);
            }
            ServerMessage::Rejected { reason } => println!("{name}: refused, {reason}"),
            ServerMessage::Joined {
                name: other, bot, ..
            } if friendly && !bot => {
                println!("{name}: {other} is here, a friend");
                line.say(ClientMessage::Friend {
                    name: other,
                    kept: true,
                })
                .await?;
            }
            ServerMessage::Befriended { by } => println!("{name}: a friend of {by}'s"),
            _ => {}
        }
    }
    println!("{name}: hung up on");
    Ok(())
}
