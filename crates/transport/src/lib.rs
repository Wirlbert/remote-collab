use anyhow::{Result, bail};
use collab_core::{protocol::Payload, session::Event};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use webrtc::{
    api::{
        APIBuilder,
        interceptor_registry::register_default_interceptors,
        media_engine::{MIME_TYPE_H264, MIME_TYPE_OPUS, MediaEngine},
    },
    data_channel::RTCDataChannel,
    ice_transport::{ice_candidate::RTCIceCandidateInit, ice_server::RTCIceServer},
    interceptor::registry::Registry,
    peer_connection::{
        RTCPeerConnection, configuration::RTCConfiguration, offer_answer_options::RTCOfferOptions,
        sdp::session_description::RTCSessionDescription, signaling_state::RTCSignalingState,
    },
    rtp_transceiver::{
        RTCRtpTransceiverInit,
        rtp_codec::{RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType},
        rtp_sender::RTCRtpSender,
        rtp_transceiver_direction::RTCRtpTransceiverDirection,
    },
    track::track_local::track_local_static_sample::TrackLocalStaticSample,
};

pub struct Host {
    pub pc: Arc<RTCPeerConnection>,
    pub track: Arc<TrackLocalStaticSample>,
    pub audio_track: Arc<TrackLocalStaticSample>,
    audio_clock: stream::AudioClock,
    pub sender: Arc<RTCRtpSender>,
    pub control: Arc<RTCDataChannel>,
    input: Arc<RTCDataChannel>,
    enabled: Arc<tokio::sync::Mutex<bool>>,
    audio_status: Arc<tokio::sync::Mutex<control::AudioStatus>>,
    pending: Vec<RTCIceCandidateInit>,
}

impl Host {
    pub async fn new(stun_servers: Vec<String>, events: UnboundedSender<Event>) -> Result<Self> {
        let codec = RTCRtpCodecCapability {
            mime_type: MIME_TYPE_H264.into(),
            clock_rate: 90_000,
            sdp_fmtp_line: "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
                .into(),
            ..Default::default()
        };
        let mut media = MediaEngine::default();
        media.register_codec(
            RTCRtpCodecParameters {
                capability: codec.clone(),
                payload_type: 125,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
        let opus = RTCRtpCodecCapability {
            mime_type: MIME_TYPE_OPUS.into(),
            clock_rate: 48_000,
            channels: 2,
            sdp_fmtp_line: "minptime=10;useinbandfec=1".into(),
            ..Default::default()
        };
        media.register_codec(
            RTCRtpCodecParameters {
                capability: opus.clone(),
                payload_type: 111,
                ..Default::default()
            },
            RTPCodecType::Audio,
        )?;
        let registry = register_default_interceptors(Registry::new(), &mut media)?;
        let api = APIBuilder::new()
            .with_media_engine(media)
            .with_interceptor_registry(registry)
            .build();
        let mut config = RTCConfiguration::default();
        if !stun_servers.is_empty() {
            config.ice_servers.push(RTCIceServer {
                urls: stun_servers,
                ..Default::default()
            });
        }
        let pc = Arc::new(api.new_peer_connection(config).await?);
        let lifecycle = events.clone();
        pc.on_ice_candidate(Box::new(move |candidate| {
            if let Some(c) = candidate.and_then(|c| c.to_json().ok()) {
                let _ = events.send(Event::Local(Payload::Candidate {
                    candidate: c.candidate,
                    sdp_mid: c.sdp_mid.filter(|v| !v.is_empty()),
                    sdp_m_line_index: c.sdp_mline_index,
                }));
            }
            Box::pin(async {})
        }));
        let track = Arc::new(TrackLocalStaticSample::new(
            codec,
            "screen".into(),
            "desktop".into(),
        ));
        let transceiver = pc
            .add_transceiver_from_track(
                track.clone(),
                Some(RTCRtpTransceiverInit {
                    direction: RTCRtpTransceiverDirection::Sendonly,
                    send_encodings: vec![],
                }),
            )
            .await?;
        let sender = transceiver.sender().await;
        let audio_track = Arc::new(TrackLocalStaticSample::new(
            opus,
            "audio".into(),
            "desktop".into(),
        ));
        pc.add_transceiver_from_track(
            audio_track.clone(),
            Some(RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Sendonly,
                send_encodings: vec![],
            }),
        )
        .await?;
        let control = pc.create_data_channel("control", None).await?;
        let input = pc
            .create_data_channel(
                "input",
                Some(
                    webrtc::data_channel::data_channel_init::RTCDataChannelInit {
                        ordered: Some(true),
                        ..Default::default()
                    },
                ),
            )
            .await?;
        let enabled = Arc::new(tokio::sync::Mutex::new(false));
        let audio_status = Arc::default();
        control::install(
            &pc,
            &control,
            lifecycle,
            enabled.clone(),
            Arc::clone(&audio_status),
        );
        Ok(Self {
            pc,
            track,
            audio_track,
            audio_clock: Default::default(),
            sender,
            control,
            input,
            enabled,
            audio_status,
            pending: Vec::new(),
        })
    }

    pub async fn offer(&self) -> Result<Payload> {
        self.local_offer(None).await
    }

    pub async fn restart_ice(&mut self) -> Result<Payload> {
        let offer = self
            .local_offer(Some(RTCOfferOptions {
                ice_restart: true,
                ..Default::default()
            }))
            .await?;
        self.pending.clear();
        Ok(offer)
    }

    async fn local_offer(&self, options: Option<RTCOfferOptions>) -> Result<Payload> {
        let offer = self.pc.create_offer(options).await?;
        let sdp = offer.sdp.clone();
        self.pc.set_local_description(offer).await?;
        Ok(Payload::Offer { sdp })
    }

    pub async fn remote(&mut self, payload: Payload) -> Result<()> {
        match payload {
            Payload::Answer { sdp } => {
                self.pc
                    .set_remote_description(RTCSessionDescription::answer(sdp)?)
                    .await?;
                for c in self.pending.drain(..) {
                    self.pc.add_ice_candidate(c).await?;
                }
            }
            Payload::Candidate {
                candidate,
                sdp_mid,
                sdp_m_line_index,
            } => {
                let c = RTCIceCandidateInit {
                    candidate,
                    sdp_mid,
                    sdp_mline_index: sdp_m_line_index,
                    username_fragment: None,
                };
                // During a restart the old remote description is still visible.
                if self.pc.signaling_state() != RTCSignalingState::HaveLocalOffer
                    && self.pc.remote_description().await.is_some()
                {
                    self.pc.add_ice_candidate(c).await?;
                } else if self.pending.len() < 256 {
                    self.pending.push(c);
                } else {
                    bail!("too many pending ICE candidates");
                }
            }
            Payload::Offer { .. } => bail!("unexpected offer"),
        }
        Ok(())
    }
}

#[tokio::test]
async fn h264_sendonly_offer() -> Result<()> {
    let (tx, _) = tokio::sync::mpsc::unbounded_channel();
    let host = Host::new(vec![], tx).await?;
    let Payload::Offer { sdp } = host.offer().await? else {
        panic!()
    };
    let sections: Vec<_> = sdp.split("\r\nm=").skip(1).collect();
    assert_eq!(sections.len(), 3);
    assert!(sections[0].starts_with("video "));
    for field in [
        "H264/90000",
        "profile-level-id=42e01f",
        "packetization-mode=1",
        "a=sendonly",
        "UDP/TLS/RTP/SAVPF",
    ] {
        assert!(sections[0].contains(field), "{field} missing in {sdp}");
    }
    assert!(sections[1].starts_with("audio "));
    for field in [
        "a=rtpmap:111 opus/48000/2",
        "minptime=10;useinbandfec=1",
        "a=sendonly",
        "msid:desktop audio",
    ] {
        assert!(sections[1].contains(field), "{field} missing in {sdp}");
    }
    assert!(sections[2].starts_with("application ") && sections[2].contains("webrtc-datachannel"));
    assert_eq!(host.control.label(), "control");
    host.pc.close().await?;
    Ok(())
}
mod stream;
pub use stream::{AudioNotice, AudioPipeline, Pipeline, StreamNotice};
mod control;
pub use control::AudioState;
