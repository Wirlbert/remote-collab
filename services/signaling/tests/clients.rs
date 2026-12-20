use collab_core::{
    client::{Notice, run},
    session::{EndReason, Event, State},
};
use tokio::{
    net::TcpListener,
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::{Duration, timeout},
};

async fn next(rx: &mut UnboundedReceiver<Notice>) -> State {
    timeout(Duration::from_secs(3), async {
        loop {
            if let Notice::State(state) = rx.recv().await.expect("client stopped") {
                return state;
            }
        }
    })
    .await
    .expect("missing state")
}

#[tokio::test]
async fn two_clients_either_side_can_leave() {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", socket.local_addr().unwrap());
    tokio::spawn(signaling::serve(socket));
    for host_leaves in [true, false] {
        let start = |event| {
            let url = url.clone();
            let (tx, rx) = unbounded_channel();
            let (out, notices) = unbounded_channel();
            tokio::spawn(async move { run(&url, event, rx, out).await });
            (tx, notices)
        };
        let (host, mut a) = start(Event::Share("A".into()));
        assert_eq!(next(&mut a).await, State::Registering);
        let State::WaitingForGuest { code, .. } = next(&mut a).await else {
            panic!()
        };
        let (guest, mut b) = start(Event::Join(code, "B".into()));
        assert_eq!(next(&mut b).await, State::Joining);
        assert_eq!(next(&mut b).await, State::AwaitingHostApproval);
        let State::AwaitingConsent {
            request_id,
            guest_name,
            ..
        } = next(&mut a).await
        else {
            panic!("expected consent prompt")
        };
        assert_eq!(guest_name, "B");
        host.send(Event::Consent(request_id, true)).unwrap();
        assert!(matches!(next(&mut a).await, State::Approving { .. }));
        let a_peer = next(&mut a).await;
        let b_peer = next(&mut b).await;
        assert_eq!(
            a_peer.peer().unwrap().session_id,
            b_peer.peer().unwrap().session_id
        );
        assert_eq!(b_peer.peer().unwrap().name, "A");
        for (commands, notices) in [(&host, &mut a), (&guest, &mut b)] {
            commands.send(Event::IceConnected).unwrap();
            assert!(matches!(next(notices).await, State::Connected { .. }));
        }
        let (leaving, local, remote) = if host_leaves {
            (&host, &mut a, &mut b)
        } else {
            (&guest, &mut b, &mut a)
        };
        leaving.send(Event::Leave).unwrap();
        assert_eq!(
            next(local).await,
            State::Ended {
                reason: EndReason::UserLeft
            }
        );
        assert_eq!(
            next(remote).await,
            State::Ended {
                reason: EndReason::PeerLeft
            }
        );
    }
}
