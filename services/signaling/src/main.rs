use std::net::SocketAddr;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let bind: SocketAddr = match args.as_slice() {
        [] => "127.0.0.1:8787".parse()?,
        [flag, value] if flag == "--bind" => value.parse()?,
        _ => return Err("usage: signaling [--bind IP:PORT]".into()),
    };
    let listener = TcpListener::bind(bind).await?;
    println!("Listening on ws://{}/ws", listener.local_addr()?);
    signaling::serve(listener).await?;
    Ok(())
}
