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
