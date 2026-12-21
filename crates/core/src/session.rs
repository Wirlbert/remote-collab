use crate::protocol::{Departure, ErrorCode, Message, Payload, Rejection};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum EndReason {
    UserLeft,
    PeerLeft,
    NetworkLost,
    Rejected,
    Timeout,
    IceFailed,
    SignalingUnreachable,
    InvalidCode,
    CodeLocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Peer {
    pub session_id: Uuid,
    pub name: String,
    pub host: bool,
    #[serde(skip)]
    pub resume_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Signaling {
    Online,
    Reconnecting,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status")]
pub enum State {
    Idle,
    Registering,
    WaitingForGuest {
        code: String,
        expires_at: i64,
    },
    AwaitingConsent {
        request_id: Uuid,
        guest_name: String,
        code: String,
        expires_at: i64,
    },
    Approving {
        request_id: Uuid,
        guest_name: String,
        code: String,
        expires_at: i64,
    },
    Joining,
    AwaitingHostApproval,
    Connecting {
        peer: Peer,
    },
    Connected {
        peer: Peer,
        interrupted: bool,
        signaling: Signaling,
    },
    Ended {
        reason: EndReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Timer {
    Consent,
    Ice,
    Recovery,
    IceRestart,
}

impl Timer {
    pub fn seconds(self) -> u64 {
        match self {
            Self::Consent => 30,
            Self::Ice => 20,
            Self::Recovery => 30,
            Self::IceRestart => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Share(String),
    Join(String, String),
    Remote(Message),
    Consent(Uuid, bool),
    Elapsed(Timer),
    IceConnected,
    IceDisconnected,
    IceFailed,
    Unreachable,
    Resumed,
    ResumeFailed,
    Bye,
    Leave,
    Local(Payload),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Send(Message),
    Arm(Timer),
    ArmAfter(Timer, u64),
    Reconnect,
    FlushQueued,
    RestartIce,
    InputSuspend,
    InputResume,
    Cancel(Timer),
    Connect(Peer),
    Deliver(Payload),
    StartCapture,
    Close,
}

impl State {
    pub fn peer(&self) -> Option<&Peer> {
        match self {
            Self::Connecting { peer } | Self::Connected { peer, .. } => Some(peer),
            _ => None,
        }
    }
}

fn connect(peer: Peer) -> (State, Vec<Effect>) {
    (
        State::Connecting { peer: peer.clone() },
        vec![Effect::Arm(Timer::Ice), Effect::Connect(peer)],
    )
}

fn end(state: &State, reason: EndReason) -> (State, Vec<Effect>) {
    let mut effects = vec![Effect::Close];
    if let Some(peer) = state.peer() {
        effects.push(Effect::Send(Message::Leave {
            session_id: peer.session_id,
        }));
    }
    (State::Ended { reason }, effects)
}

pub fn step(state: State, event: Event) -> (State, Vec<Effect>) {
    use Effect::*;
    use EndReason as R;
    use Event::*;
    use Message as M;
    use State::*;
    match (&state, event) {
        (Idle, Share(device_name)) => (Registering, vec![Send(M::Register { device_name })]),
        (Idle, Join(code, device_name)) => (Joining, vec![Send(M::Join { code, device_name })]),
        (Idle | Ended { .. }, _) => (state, vec![]),
        (_, Leave) => end(&state, R::UserLeft),
        (_, Bye) if state.peer().is_some() => end(&state, R::PeerLeft),
        (
            Connected {
                peer,
                signaling: Signaling::Online,
                interrupted,
            },
            Unreachable,
        ) => {
            let (signaling, effects) = if peer.resume_token.is_some() {
                (Signaling::Reconnecting, vec![Reconnect])
            } else {
                (Signaling::Unavailable, vec![])
            };
            (
                Connected {
                    peer: peer.clone(),
                    interrupted: *interrupted,
                    signaling,
                },
                effects,
            )
        }
        (Connected { .. }, Unreachable) => (state, vec![]),
        (_, Unreachable) => end(&state, R::SignalingUnreachable),
        (
            Connected {
                peer, interrupted, ..
            },
            Resumed,
        ) => (
            Connected {
                peer: peer.clone(),
                interrupted: *interrupted,
                signaling: Signaling::Online,
            },
            vec![FlushQueued],
        ),
        (
            Connected {
                interrupted: true, ..
            },
            ResumeFailed,
        ) => end(&state, R::NetworkLost),
        // A rejected restart after server-side expiry must not reset the P2P deadline.
        (
            Connected {
                peer, interrupted, ..
            },
            ResumeFailed | Remote(M::Error { .. }),
        ) => (
            Connected {
                peer: peer.clone(),
                interrupted: *interrupted,
                signaling: Signaling::Unavailable,
            },
            vec![],
        ),
        (_, Remote(M::Error { code, .. })) => end(
            &state,
            match code {
                ErrorCode::InvalidCode | ErrorCode::CodeExpired => R::InvalidCode,
                ErrorCode::CodeLocked => R::CodeLocked,
                _ => R::SignalingUnreachable,
            },
        ),
        (Registering, Remote(M::Registered { code, expires_at })) => {
            (WaitingForGuest { code, expires_at }, vec![])
        }
        (
            WaitingForGuest { code, expires_at },
            Remote(M::Request {
                request_id,
                guest_name,
            }),
        ) => (
            AwaitingConsent {
                code: code.clone(),
                expires_at: *expires_at,
                request_id,
                guest_name,
            },
            vec![Arm(Timer::Consent)],
        ),
        (
            AwaitingConsent {
                request_id,
                code,
                expires_at,
                ..
            }
            | Approving {
                request_id,
                code,
                expires_at,
                ..
            },
            Remote(M::Cancelled {
                request_id: cancelled,
            }),
        ) if cancelled == *request_id => (
            WaitingForGuest {
                code: code.clone(),
                expires_at: *expires_at,
            },
            vec![Cancel(Timer::Consent)],
        ),
        (
            AwaitingConsent {
                request_id,
                guest_name,
                code,
                expires_at,
            },
            e @ (Consent(..) | Elapsed(Timer::Consent)),
        ) => {
            let accept = match e {
                Consent(id, _) if id != *request_id => return (state, vec![]),
                Consent(_, accept) => accept,
                _ => false,
            };
            let next = if accept {
                Approving {
                    request_id: *request_id,
                    guest_name: guest_name.clone(),
                    code: code.clone(),
                    expires_at: *expires_at,
                }
            } else {
                WaitingForGuest {
                    code: code.clone(),
                    expires_at: *expires_at,
                }
            };
            (
                next,
                vec![
                    Cancel(Timer::Consent),
                    Send(M::Decision {
                        request_id: *request_id,
                        accept,
                    }),
                ],
            )
        }
        (
            Approving { guest_name, .. },
            Remote(M::Started {
                session_id,
                resume_token,
            }),
        ) => connect(Peer {
            session_id,
            resume_token,
            name: guest_name.clone(),
            host: true,
        }),
        (Joining, Remote(M::Pending)) => (AwaitingHostApproval, vec![]),
        (
            AwaitingHostApproval,
            Remote(M::Accepted {
                session_id,
                host_name,
                resume_token,
            }),
        ) => connect(Peer {
            session_id,
            resume_token,
            name: host_name,
            host: false,
        }),
        (AwaitingHostApproval, Remote(M::Rejected { reason })) => end(
            &state,
            if reason == Rejection::Rejected {
                R::Rejected
            } else {
                R::Timeout
            },
        ),
        (Connecting { peer }, IceConnected) => {
            let mut effects = vec![Cancel(Timer::Ice)];
            if peer.host {
                effects.push(StartCapture);
            }
            (
                Connected {
                    peer: peer.clone(),
                    interrupted: false,
                    signaling: Signaling::Online,
                },
                effects,
            )
        }
        (Connecting { .. }, Elapsed(Timer::Ice) | IceFailed) => end(&state, R::IceFailed),
        (
            Connected {
                peer,
                signaling,
                interrupted: false,
            },
            IceDisconnected | IceFailed,
        ) => {
            let mut effects = vec![InputSuspend, Arm(Timer::Recovery)];
            if peer.host {
                effects.push(Arm(Timer::IceRestart));
            }
            (
                Connected {
                    peer: peer.clone(),
                    signaling: *signaling,
                    interrupted: true,
                },
                effects,
            )
        }
        (
            Connected {
                peer,
                signaling,
                interrupted: true,
            },
            IceConnected,
        ) => (
            Connected {
                peer: peer.clone(),
                signaling: *signaling,
                interrupted: false,
            },
            vec![
                Cancel(Timer::Recovery),
                Cancel(Timer::IceRestart),
                InputResume,
            ],
        ),
        (
            Connected {
                peer,
                interrupted: true,
                ..
            },
            Elapsed(Timer::IceRestart),
        ) if peer.host => (state, vec![RestartIce, ArmAfter(Timer::IceRestart, 10)]),
        (
            Connected {
                interrupted: true, ..
            },
            Elapsed(Timer::Recovery),
        ) => end(&state, R::NetworkLost),
        (
            Connected {
                interrupted: false, ..
            },
            Remote(M::PeerLeft {
                reason: Departure::Disconnected,
                ..
            }),
        ) => (state, vec![]),
        (_, Remote(M::PeerLeft { session_id, reason }))
            if state.peer().is_some_and(|p| p.session_id == session_id) =>
        {
            end(
                &state,
                match reason {
                    Departure::Left => R::PeerLeft,
                    Departure::Disconnected => R::NetworkLost,
                },
            )
        }
        (
            _,
            Remote(M::Signal {
                session_id,
                payload,
            }),
        ) if state.peer().is_some_and(|p| p.session_id == session_id) => {
            (state, vec![Deliver(payload)])
        }
        (Connecting { peer } | Connected { peer, .. }, Local(payload)) => (
            state.clone(),
            vec![Send(M::Signal {
                session_id: peer.session_id,
                payload,
            })],
        ),
        _ => (state, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EndReason as R;
    use Event::*;
    use Message as M;
    use State::*;

    fn consent() -> State {
        let (registering, _) = step(Idle, Share("A".into()));
        let (waiting, _) = step(
            registering,
            Remote(M::Registered {
                code: "000123".into(),
                expires_at: 42,
            }),
        );
        assert!(matches!(&waiting, WaitingForGuest { code, .. } if code=="000123"));
        let (prompt, fx) = step(
            waiting,
            Remote(M::Request {
                request_id: Uuid::nil(),
                guest_name: "B".into(),
            }),
        );
        assert_eq!(fx, vec![Effect::Arm(Timer::Consent)]);
        prompt
    }

    fn pending() -> State {
        let (joining, _) = step(Idle, Join("000123".into(), "B".into()));
        step(joining, Remote(M::Pending)).0
    }

    fn connecting(host: bool) -> State {
        let session_id = Uuid::nil();
        let (s, fx) = if host {
            let prompt = consent();
            assert!(
                step(
                    prompt.clone(),
                    Remote(M::Started {
                        session_id,
                        resume_token: None
                    })
                )
                .1
                .is_empty()
            );
            step(
                step(prompt, Consent(Uuid::nil(), true)).0,
                Remote(M::Started {
                    session_id,
                    resume_token: Some("secret".into()),
                }),
            )
        } else {
            step(
                pending(),
                Remote(M::Accepted {
                    session_id,
                    host_name: "A".into(),
                    resume_token: Some("secret".into()),
                }),
            )
        };
        assert!(fx.contains(&Effect::Arm(Timer::Ice)));
        assert_eq!(s.peer().unwrap().name, if host { "B" } else { "A" });
        s
    }

    #[test]
    fn cancellation_only_clears_the_matching_request() {
        let id = Uuid::nil();
        let old = Uuid::new_v4();
        let prompt = consent();
        assert_eq!(
            step(prompt.clone(), Consent(old, true)),
            (prompt.clone(), vec![])
        );
        for state in [prompt, step(consent(), Consent(id, true)).0] {
            assert_eq!(
                step(state.clone(), Remote(M::Cancelled { request_id: old })),
                (state.clone(), vec![])
            );
            assert_eq!(
                step(state, Remote(M::Cancelled { request_id: id })),
                (
                    WaitingForGuest {
                        code: "000123".into(),
                        expires_at: 42
                    },
                    vec![Effect::Cancel(Timer::Consent)]
                )
            );
        }
    }

    #[test]
    fn reject_or_timeout() {
        assert_eq!(Timer::Consent.seconds(), 30);
        for (action, reason, expected) in [
            (
                Consent(Uuid::nil(), false),
                Rejection::Rejected,
                R::Rejected,
            ),
            (Elapsed(Timer::Consent), Rejection::Timeout, R::Timeout),
        ] {
            let (s, fx) = step(consent(), action);
            assert!(matches!(s, WaitingForGuest { .. }));
            assert!(fx.contains(&Effect::Send(M::Decision {
                request_id: Uuid::nil(),
                accept: false
            })));
            assert_eq!(
                step(pending(), Remote(M::Rejected { reason })).0,
                Ended { reason: expected }
            );
        }
    }

    #[test]
    fn allow_ice_and_disconnect_both_roles() {
        assert_eq!((Timer::Ice.seconds(), Timer::Recovery.seconds()), (20, 30));
        for host in [true, false] {
            let s = connecting(host);
            assert_eq!(
                step(s.clone(), Elapsed(Timer::Ice)).0,
                Ended {
                    reason: R::IceFailed
                }
            );
            let (s, fx) = step(s, IceConnected);
            assert_eq!(fx.contains(&Effect::StartCapture), host);
            for (e, r) in [
                (Leave, R::UserLeft),
                (Bye, R::PeerLeft),
                (
                    Remote(M::PeerLeft {
                        session_id: Uuid::nil(),
                        reason: Departure::Left,
                    }),
                    R::PeerLeft,
                ),
            ] {
                let (done, fx) = step(s.clone(), e);
                assert_eq!(done, Ended { reason: r });
                assert_eq!(fx[0], Effect::Close);
            }
        }
    }

    fn connected(host: bool) -> State {
        let s = step(connecting(host), IceConnected).0;
        assert_eq!(s.peer().unwrap().resume_token.as_deref(), Some("secret"));
        assert!(!serde_json::to_string(&s).unwrap().contains("secret"));
        s
    }
    fn interrupted(host: bool) -> State {
        step(connected(host), IceDisconnected).0
    }

    #[test]
    fn signal_loss_reconnects_both_roles() {
        for host in [true, false] {
            let (s, fx) = step(connected(host), Unreachable);
            assert!(matches!(
                s,
                Connected {
                    signaling: Signaling::Reconnecting,
                    interrupted: false,
                    ..
                }
            ));
            assert_eq!(fx, [Effect::Reconnect]);
            assert_eq!(step(s.clone(), Unreachable), (s, vec![]));
        }
    }
    #[test]
    fn legacy_signal_loss_keeps_peer() {
        let mut s = connected(true);
        if let Connected { peer, .. } = &mut s {
            peer.resume_token = None;
        }
        let (s, fx) = step(s, Unreachable);
        assert!(matches!(
            s,
            Connected {
                signaling: Signaling::Unavailable,
                ..
            }
        ));
        assert!(fx.is_empty());
    }
    #[test]
    fn resumed_flushes_while_interrupted() {
        let s = interrupted(true);
        assert_eq!(
            step(step(s.clone(), Unreachable).0, Resumed),
            (s, vec![Effect::FlushQueued])
        );
    }
    #[test]
    fn resume_failure_depends_on_ice() {
        let s = step(connected(false), Unreachable).0;
        let failed = step(s.clone(), ResumeFailed).0;
        assert!(matches!(
            failed,
            Connected {
                signaling: Signaling::Unavailable,
                ..
            }
        ));
        assert_eq!(
            step(step(s, IceDisconnected).0, ResumeFailed).0,
            Ended {
                reason: R::NetworkLost
            }
        );
    }
    #[test]
    fn interruption_suspends_and_only_host_arms_restart() {
        assert_eq!(Timer::IceRestart.seconds(), 3);
        for host in [true, false] {
            for e in [IceDisconnected, IceFailed] {
                let (s, fx) = step(connected(host), e);
                assert!(matches!(
                    s,
                    Connected {
                        interrupted: true,
                        ..
                    }
                ));
                assert!(fx.contains(&Effect::InputSuspend));
                assert!(fx.contains(&Effect::Arm(Timer::Recovery)));
                assert_eq!(fx.contains(&Effect::Arm(Timer::IceRestart)), host);
            }
        }
    }
    #[test]
    fn repeated_failures_do_not_extend_recovery() {
        let s = interrupted(true);
        for e in [IceFailed, IceDisconnected] {
            assert_eq!(step(s.clone(), e), (s.clone(), vec![]));
        }
    }
    #[test]
    fn restored_ice_cancels_both_and_resumes_input() {
        assert_eq!(
            step(interrupted(true), IceConnected),
            (
                connected(true),
                vec![
                    Effect::Cancel(Timer::Recovery),
                    Effect::Cancel(Timer::IceRestart),
                    Effect::InputResume
                ]
            )
        );
    }
    #[test]
    fn only_interrupted_host_restarts_every_ten_seconds() {
        assert_eq!(
            step(interrupted(true), Elapsed(Timer::IceRestart)).1,
            [Effect::RestartIce, Effect::ArmAfter(Timer::IceRestart, 10)]
        );
        for s in [connected(true), interrupted(false)] {
            assert!(step(s, Elapsed(Timer::IceRestart)).1.is_empty());
        }
    }
    #[test]
    fn recovery_expires() {
        assert_eq!(
            step(interrupted(false), Elapsed(Timer::Recovery)).0,
            Ended {
                reason: R::NetworkLost
            }
        );
    }
    fn disconnected() -> Event {
        Remote(M::PeerLeft {
            session_id: Uuid::nil(),
            reason: Departure::Disconnected,
        })
    }
    #[test]
    fn peer_signal_loss_does_not_end_healthy_ice() {
        let s = connected(false);
        assert_eq!(step(s.clone(), disconnected()), (s, vec![]));
    }
    fn bad_request() -> Event {
        Remote(M::Error {
            code: ErrorCode::BadRequest,
            message: String::new(),
        })
    }
    #[test]
    fn bad_request_preserves_connected_peer() {
        for host in [true, false] {
            let s = connected(host);
            let peer = s.peer().unwrap().clone();
            assert_eq!(
                step(s, bad_request()),
                (
                    Connected {
                        peer,
                        interrupted: false,
                        signaling: Signaling::Unavailable,
                    },
                    vec![]
                )
            );
        }
        assert_eq!(
            step(connecting(true), bad_request()).0,
            Ended {
                reason: R::SignalingUnreachable
            }
        );
    }
    #[test]
    fn rejected_restart_after_peer_expiry_waits_for_recovery() {
        let (s, _) = step(connected(true), disconnected());
        let (s, fx) = step(s, IceDisconnected);
        assert!(fx.contains(&Effect::Arm(Timer::Recovery)));
        let (s, fx) = step(s, Elapsed(Timer::IceRestart));
        assert!(fx.contains(&Effect::RestartIce));
        let (s, fx) = step(s, bad_request());
        assert!(fx.is_empty());
        assert!(matches!(
            s,
            Connected {
                interrupted: true,
                signaling: Signaling::Unavailable,
                ..
            }
        ));
        assert_eq!(
            step(s, Elapsed(Timer::Recovery)).0,
            Ended {
                reason: R::NetworkLost
            }
        );
    }
    #[test]
    fn peer_signal_loss_during_interruption_ends() {
        assert_eq!(
            step(interrupted(true), disconnected()).0,
            Ended {
                reason: R::NetworkLost
            }
        );
    }
    #[test]
    fn signal_loss_before_connected_ends() {
        for s in [Registering, consent(), pending(), connecting(true)] {
            assert_eq!(
                step(s, Unreachable).0,
                Ended {
                    reason: R::SignalingUnreachable
                }
            );
        }
    }

    #[test]
    fn local_leave_keeps_user_left_after_late_peer_events_for_both_roles() {
        for host in [true, false] {
            let (connected, _) = step(connecting(host), IceConnected);
            let session_id = connected.peer().unwrap().session_id;
            let (ended, _) = step(connected, Leave);
            assert_eq!(
                ended,
                Ended {
                    reason: R::UserLeft
                }
            );
            for event in [
                Bye,
                Remote(M::PeerLeft {
                    session_id,
                    reason: Departure::Left,
                }),
                Remote(M::PeerLeft {
                    session_id,
                    reason: Departure::Disconnected,
                }),
            ] {
                assert_eq!(step(ended.clone(), event), (ended.clone(), vec![]));
            }
        }
    }

    #[test]
    fn invalid_expired_locked_and_unreachable() {
        for (code, reason) in [
            (ErrorCode::CodeExpired, R::InvalidCode),
            (ErrorCode::InvalidCode, R::InvalidCode),
            (ErrorCode::CodeLocked, R::CodeLocked),
        ] {
            assert_eq!(
                step(
                    Joining,
                    Remote(M::Error {
                        code,
                        message: String::new()
                    })
                )
                .0,
                Ended { reason }
            );
        }
        assert_eq!(
            step(Registering, Unreachable).0,
            Ended {
                reason: R::SignalingUnreachable
            }
        );
    }
}
