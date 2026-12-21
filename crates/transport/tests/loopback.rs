use anyhow::Result;
use capture::{Frame, FrameSource, Pixels, SoftwareEncoder};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc::unbounded_channel, time::timeout};
use transport::Host;
use webrtc::{
    api::{APIBuilder, media_engine::MediaEngine},
    peer_connection::{RTCPeerConnection, peer_connection_state::RTCPeerConnectionState},
    rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication,
    rtp::{codecs::h264::H264Packet, packetizer::Depacketizer},
};

struct Synthetic(u8);
impl FrameSource for Synthetic {
    fn size(&self) -> (u32, u32) {
        (320, 180)
    }
    fn next_frame(&mut self) -> Result<Frame> {
        let mut data = vec![128; 320 * 180 * 3 / 2];
        self.0 = self.0.wrapping_add(1);
        data[..320 * 180].fill(self.0);
        Ok(Frame {
            size: self.size(),
            pixels: Pixels::I420(data),
            timestamp: Instant::now(),
        })
    }
}

async fn receiver() -> Result<Arc<RTCPeerConnection>> {
    let mut media = MediaEngine::default();
    media.register_default_codecs()?;
    Ok(Arc::new(
        APIBuilder::new()
            .with_media_engine(media)
            .build()
            .new_peer_connection(Default::default())
            .await?,
    ))
}

async fn pair(host: &Host, guest: &RTCPeerConnection) -> Result<()> {
    let mut gathered = host.pc.gathering_complete_promise().await;
    host.offer().await?;
    gathered.recv().await;
    guest
        .set_remote_description(host.pc.local_description().await.unwrap())
        .await?;
    let mut gathered = guest.gathering_complete_promise().await;
    guest
        .set_local_description(guest.create_answer(None).await?)
        .await?;
    gathered.recv().await;
    host.pc
        .set_remote_description(guest.local_description().await.unwrap())
        .await?;
    timeout(Duration::from_secs(8), async {
        while host.pc.connection_state() != RTCPeerConnectionState::Connected {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn video_and_pli() -> Result<()> {
    let (tx, _) = unbounded_channel();
    let host = Host::new(vec![], tx).await?;
    let guest = receiver().await?;
    let (tracks, mut rx) = unbounded_channel();
    guest.on_track(Box::new(move |track, _, _| {
        let _ = tracks.send(track);
        Box::pin(async {})
    }));
    pair(&host, &guest).await?;
    let (notices, _) = unbounded_channel();
    let pipeline = host.stream(
        || {
            Ok((
                Box::new(Synthetic(0)),
                None,
                Box::new(SoftwareEncoder::new(None)?),
            ))
        },
        notices,
    );
    let track = timeout(Duration::from_secs(4), rx.recv()).await?.unwrap();
    let mut frames = 0;
    let mut decoder = H264Packet::default();
    timeout(Duration::from_secs(5), async {
        while frames < 30 {
            let (pkt, _) = track.read_rtp().await?;
            decoder.depacketize(&pkt.payload)?;
            if pkt.header.marker {
                frames += 1;
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    guest
        .write_rtcp(&[Box::new(PictureLossIndication {
            sender_ssrc: 1,
            media_ssrc: track.ssrc(),
        })])
        .await?;
    timeout(Duration::from_secs(1), async {
        loop {
            let (pkt, _) = track.read_rtp().await?;
            let nal = decoder.depacketize(&pkt.payload)?;
            if nal
                .windows(4)
                .any(|b| b[..3] == [0, 0, 1] && b[3] & 31 == 5)
            {
                break;
            }
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    drop(pipeline);
    host.pc.close().await?;
    guest.close().await?;
    Ok(())
}

use collab_core::session::{EndReason, Peer, State, step};

#[tokio::test]
async fn control_heartbeat_and_close() -> Result<()> {
    let (tx, mut events) = unbounded_channel();
    let host = Host::new(vec![], tx).await?;
    let guest = receiver().await?;
    let (input_tx, input_rx) = std::sync::mpsc::channel();
    host.forward_input(input_tx);
    let (channels, mut inputs) = unbounded_channel();
    let (tx, mut messages) = unbounded_channel();
    guest.on_data_channel(Box::new(move |dc| {
        let messages = tx.clone();
        let channels = channels.clone();
        Box::pin(async move {
            if dc.label() == "input" {
                let _ = channels.send(dc);
                return;
            }
            assert_eq!(dc.label(), "control");
            dc.on_message(Box::new(move |msg| {
                let _ = messages.send(msg.data);
                Box::pin(async {})
            }));
        })
    }));
    pair(&host, &guest).await?;
    let input = timeout(Duration::from_secs(4), inputs.recv())
        .await?
        .unwrap();
    assert!(input.ordered());
    assert_eq!(input.max_retransmits(), None);
    assert_eq!(
        timeout(Duration::from_secs(4), messages.recv())
            .await?
            .unwrap()
            .as_ref(),
        br#"{"t":"control","enabled":false}"#
    );
    host.set_control(true).await?;
    host.input_blocked(input::protocol::Reason::OwnWindow)
        .await?;
    host.menu_open(input::injector::MenuOpen {
        token: 7,
        x: 0.12,
        y: 0.08,
        items: vec![input::injector::MenuItem::Command {
            label: "Save".into(),
            id: 3,
            enabled: true,
            checked: false,
        }],
    })
    .await?;
    host.input_feedback(input::protocol::Notice::Windows {
        token: 9,
        items: vec![input::protocol::WindowItem {
            id: 0,
            title: "Editor".into(),
        }],
    })
    .await?;
    host.input_feedback(input::protocol::Notice::ComboUnverified)
        .await?;
    for expected in [
        r#"{"t":"control","enabled":true}"#,
        r#"{"t":"input.blocked","reason":"own-window"}"#,
        r#"{"t":"menu.open","token":7,"x":0.12,"y":0.08,"items":[{"label":"Save","id":3,"enabled":true,"checked":false}]}"#,
        r#"{"t":"windows","token":9,"items":[{"id":0,"title":"Editor"}]}"#,
        r#"{"t":"combo.unverified"}"#,
    ] {
        assert_eq!(
            timeout(Duration::from_secs(1), messages.recv())
                .await?
                .unwrap()
                .as_ref(),
            expected.as_bytes()
        );
    }
    for text in ["first", "second", "third"] {
        input.send_text(text).await?;
    }
    tokio::task::spawn_blocking(move || {
        for expected in ["first", "second", "third"] {
            assert_eq!(
                input_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                expected
            );
        }
    })
    .await?;
    assert_eq!(
        timeout(Duration::from_secs(4), messages.recv())
            .await?
            .unwrap()
            .as_ref(),
        br#"{"t":"ping"}"#
    );
    let mut state = State::Connecting {
        peer: Peer {
            resume_token: None,
            session_id: uuid::Uuid::nil(),
            name: "B".into(),
            host: true,
        },
    };
    while let Ok(event) = events.try_recv() {
        state = step(state, event).0;
    }
    assert!(matches!(state, State::Connected { .. }));
    timeout(Duration::from_secs(2), async {
        guest.close().await.unwrap();
        while let Some(e) = events.recv().await {
            state = step(state.clone(), e).0;
            if matches!(state, State::Ended { .. }) {
                break;
            }
        }
    })
    .await?;
    assert_eq!(
        state,
        State::Ended {
            reason: EndReason::PeerLeft
        }
    );
    host.close().await;
    Ok(())
}

#[tokio::test]
async fn restart_ice_preserves_control() -> Result<()> {
    use collab_core::{protocol::Payload, session::Event};
    use webrtc::{
        data_channel::data_channel_state::RTCDataChannelState,
        ice_transport::ice_connection_state::RTCIceConnectionState as Ice,
    };
    let (tx, mut events) = unbounded_channel();
    let mut host = Host::new(vec![], tx).await?;
    let guest = receiver().await?;
    let (channels, mut rx) = unbounded_channel();
    let (messages, mut incoming) = unbounded_channel();
    guest.on_data_channel(Box::new(move |dc| {
        if dc.label() == "control" {
            let messages = messages.clone();
            dc.on_message(Box::new(move |msg| {
                let _ = messages.send(msg.data);
                Box::pin(async {})
            }));
            let _ = channels.send(dc);
        }
        Box::pin(async {})
    }));
    pair(&host, &guest).await?;
    let control = timeout(Duration::from_secs(4), rx.recv()).await?.unwrap();
    // Complete the initial SCTP handshake and observe a heartbeat before disrupting ICE.
    timeout(Duration::from_secs(5), async {
        while incoming.recv().await.unwrap().as_ref() != br#"{"t":"ping"}"# {}
    })
    .await
    .expect("initial control heartbeat");
    control.send_text(r#"{"t":"ping"}"#).await?;
    // Let the SCTP delayed acknowledgement for the first heartbeat complete.
    tokio::time::sleep(Duration::from_millis(500)).await;
    while events.try_recv().is_ok() {}
    let old = host.pc.local_description().await.unwrap().sdp;
    let Payload::Offer { sdp } = host.restart_ice().await? else {
        panic!()
    };
    let audio_line = |s: &str| {
        s.lines()
            .find(|line| line.starts_with("m=audio "))
            .unwrap()
            .to_owned()
    };
    assert_eq!(audio_line(&old), audio_line(&sdp));
    assert!(sdp.contains("a=rtpmap:111 opus/48000/2"));
    assert!(sdp.contains("useinbandfec=1"));
    assert_ne!(
        old.lines().find(|s| s.starts_with("a=ice-ufrag:")),
        sdp.lines().find(|s| s.starts_with("a=ice-ufrag:"))
    );
    timeout(Duration::from_secs(8), async {
        // As for the initial handshake, exchange complete descriptions so neither
        // side loses a late trickle candidate when the first pair is selected.
        host.pc.gathering_complete_promise().await.recv().await;
        guest
            .set_remote_description(host.pc.local_description().await.unwrap())
            .await?;
        let answer = guest.create_answer(None).await?;
        guest.set_local_description(answer).await?;
        guest.gathering_complete_promise().await.recv().await;
        host.remote(Payload::Answer {
            sdp: guest.local_description().await.unwrap().sdp,
        })
        .await?;
        // Ignore any Connected state still visible from the initial handshake.
        loop {
            match events.recv().await.unwrap() {
                Event::IceConnected => break,
                Event::Bye => anyhow::bail!("control closed during restart"),
                _ => {}
            }
        }
        while ![host.pc.ice_connection_state(), guest.ice_connection_state()]
            .iter()
            .all(|s| matches!(s, Ice::Connected | Ice::Completed))
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .expect("restart handshake")?;
    assert_eq!(control.ready_state(), RTCDataChannelState::Open);
    assert_eq!(host.control.ready_state(), RTCDataChannelState::Open);
    host.set_control(true).await?;
    timeout(Duration::from_secs(8), async {
        while incoming.recv().await.unwrap().as_ref() != br#"{"t":"control","enabled":true}"# {}
    })
    .await
    .expect("post-restart Host control");
    control.send_text(r#"{"t":"bye"}"#).await?;
    timeout(Duration::from_secs(8), async {
        while events.recv().await.unwrap() != Event::Bye {}
    })
    .await
    .expect("post-restart Guest control");
    assert_eq!(host.control.ready_state(), RTCDataChannelState::Open);
    host.close().await;
    guest.close().await?;
    Ok(())
}
