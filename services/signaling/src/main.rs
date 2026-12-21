use std::net::SocketAddr;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    const USAGE: &str = "usage: signaling [--bind IP:PORT] [--resume-grace-secs N]";
    let mut args = std::env::args().skip(1);
    let mut bind: SocketAddr = "127.0.0.1:8787".parse()?;
    let mut grace = signaling::DEFAULT_GRACE_SECS;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--bind" => bind = value.parse()?,
            "--resume-grace-secs" => grace = value.parse()?,
            _ => return Err(USAGE.into()),
        }
    }
    let listener = TcpListener::bind(bind).await?;
    println!("Listening on ws://{}/ws", listener.local_addr()?);
    signaling::serve_with_grace(listener, grace).await?;
    Ok(())
}
