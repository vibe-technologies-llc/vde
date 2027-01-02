use crate::{
    Address, Garbled, Reason,
    ftp::reply::{
        DataPortError, Features, Reply, parse_epsv_port, parse_feat, parse_mdtm, parse_pasv_port,
        parse_size,
    },
    http::Halt,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Goal {
    Inspect,
    Retrieve { offset: u64, probe_rest: bool },
}

#[derive(Clone, Debug)]
pub(crate) enum Credentials {
    Anonymous,
    Named { user: String, password: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Send(String),
    UpgradeTls,
    ConnectData {
        port: u16,
        encrypted: bool,
    },
    ReadyToRead {
        size: Option<u64>,
        modified: Option<String>,
        can_resume: bool,
        encrypted: bool,
    },
    Inspected {
        size: Option<u64>,
        modified: Option<String>,
        can_resume: bool,
        encrypted: bool,
    },
    RestRefused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Greeting,
    PreLoginFeat,
    AuthTls,
    Pbsz,
    Prot,
    User,
    Pass,
    PostLoginFeat,
    Utf8,
    TypeI,
    Size,
    Mdtm,
    ProbeDirForInspect,
    Epsv,
    Pasv,
    ProbeRest,
    Rest,
    Retr,
    ProbeDirAfterRetr,
}

pub(crate) struct FtpMachine {
    address: Address,
    path: String,
    credentials: Credentials,
    goal: Goal,
    may_send_plain_sign_in: bool,
    encrypted: bool,
    tls_offered: bool,
    got_feat: bool,
    features: Features,
    size: Option<u64>,
    modified: Option<String>,
    can_resume: bool,
    phase: Phase,
}

impl FtpMachine {
    pub(crate) fn new(
        address: Address,
        credentials: Credentials,
        goal: Goal,
        implicit_tls: bool,
        may_send_plain_sign_in: bool,
    ) -> Result<Self, Halt> {
        let raw_path = address.decoded_path();

        if raw_path
            .iter()
            .any(|byte| matches!(*byte, b'\r' | b'\n' | 0))
        {
            return Err(Reason::Garbled {
                host: address.bare_host().to_owned(),
                what: Garbled::Head,
            }
            .into());
        }

        let path = String::from_utf8(raw_path).map_err(|_| Reason::Garbled {
            host: address.bare_host().to_owned(),
            what: Garbled::Head,
        })?;

        if path.is_empty() || path.ends_with('/') {
            return Err(Reason::IsAFolder.into());
        }

        if let Credentials::Named { user, password } = &credentials
            && (has_forbidden(user) || has_forbidden(password))
        {
            return Err(Reason::Garbled {
                host: address.bare_host().to_owned(),
                what: Garbled::Head,
            }
            .into());
        }

        Ok(Self {
            address,
            path,
            credentials,
            goal,
            may_send_plain_sign_in,
            encrypted: implicit_tls,
            tls_offered: implicit_tls,
            got_feat: false,
            features: Features::default(),
            size: None,
            modified: None,
            can_resume: false,
            phase: Phase::Greeting,
        })
    }

    pub(crate) fn on_reply(&mut self, reply: Reply) -> Result<Action, Halt> {
        match self.phase {
            Phase::Greeting => {
                if reply.code != 220 {
                    return Err(ftp_error(&self.address, reply.code));
                }

                if self.encrypted {
                    self.phase = Phase::Pbsz;
                    Ok(Action::Send("PBSZ 0\r\n".to_owned()))
                } else {
                    self.phase = Phase::PreLoginFeat;
                    Ok(Action::Send("FEAT\r\n".to_owned()))
                }
            }

            Phase::PreLoginFeat => {
                if reply.code == 211 {
                    self.got_feat = true;
                    self.features = parse_feat(&reply);

                    if self.features.auth_tls {
                        self.tls_offered = true;
                        self.phase = Phase::AuthTls;
                        return Ok(Action::Send("AUTH TLS\r\n".to_owned()));
                    }
                }

                self.begin_login()
            }

            Phase::AuthTls => {
                if reply.code == 234 {
                    Ok(Action::UpgradeTls)
                } else {
                    Err(Reason::TlsFailed {
                        host: self.address.bare_host().to_owned(),
                    }
                    .into())
                }
            }

            Phase::Pbsz => {
                if reply.code == 200 {
                    self.phase = Phase::Prot;
                    Ok(Action::Send("PROT P\r\n".to_owned()))
                } else {
                    Err(Reason::TlsFailed {
                        host: self.address.bare_host().to_owned(),
                    }
                    .into())
                }
            }

            Phase::Prot => {
                if reply.code == 200 {
                    self.begin_login()
                } else {
                    Err(Reason::TlsFailed {
                        host: self.address.bare_host().to_owned(),
                    }
                    .into())
                }
            }

            Phase::User => match reply.code {
                230 => self.after_login(),

                331 => {
                    let password = match &self.credentials {
                        Credentials::Anonymous => "anonymous@",
                        Credentials::Named { password, .. } => password.as_str(),
                    };

                    self.phase = Phase::Pass;
                    Ok(Action::Send(format!("PASS {password}\r\n")))
                }

                530 | 332 => Err(Halt::NeedsSignIn {
                    server: self.address.clone(),
                    realm: String::new(),
                    refused: matches!(self.credentials, Credentials::Named { .. }),
                }),
                code => Err(ftp_error(&self.address, code)),
            },

            Phase::Pass => match reply.code {
                230 | 202 => self.after_login(),
                530 | 332 => Err(Halt::NeedsSignIn {
                    server: self.address.clone(),
                    realm: String::new(),
                    refused: matches!(self.credentials, Credentials::Named { .. }),
                }),
                code => Err(ftp_error(&self.address, code)),
            },

            Phase::PostLoginFeat => {
                if reply.code == 211 {
                    self.got_feat = true;
                    self.features = parse_feat(&reply);
                }

                self.after_feat()
            }

            Phase::Utf8 => {
                self.phase = Phase::TypeI;
                Ok(Action::Send("TYPE I\r\n".to_owned()))
            }

            Phase::TypeI => {
                if reply.code != 200 {
                    return Err(ftp_error(&self.address, reply.code));
                }

                self.phase = Phase::Size;
                Ok(Action::Send(format!("SIZE {}\r\n", self.path)))
            }

            Phase::Size => {
                if reply.code == 213 {
                    self.size = parse_size(&reply);
                }

                self.phase = Phase::Mdtm;
                Ok(Action::Send(format!("MDTM {}\r\n", self.path)))
            }

            Phase::Mdtm => {
                if reply.code == 213 {
                    self.modified = parse_mdtm(&reply);
                }

                self.can_resume = self.features.rest_stream && self.size.is_some();

                match self.goal {
                    Goal::Inspect => {
                        if self.size.is_none() {
                            self.phase = Phase::ProbeDirForInspect;
                            Ok(Action::Send(format!("CWD {}\r\n", self.path)))
                        } else {
                            Ok(Action::Inspected {
                                size: self.size,
                                modified: self.modified.clone(),
                                can_resume: self.can_resume,
                                encrypted: self.encrypted,
                            })
                        }
                    }

                    Goal::Retrieve { .. } => {
                        self.phase = Phase::Epsv;
                        Ok(Action::Send("EPSV\r\n".to_owned()))
                    }
                }
            }

            Phase::ProbeDirForInspect => {
                if reply.code == 250 {
                    return Err(Reason::IsAFolder.into());
                }

                Ok(Action::Inspected {
                    size: self.size,
                    modified: self.modified.clone(),
                    can_resume: self.can_resume,
                    encrypted: self.encrypted,
                })
            }

            Phase::Epsv => {
                if reply.code == 229 {
                    let port = parse_epsv_port(reply.first_line())
                        .map_err(|err| data_port_error(&self.address, err))?;

                    Ok(Action::ConnectData {
                        port,
                        encrypted: self.encrypted,
                    })
                } else {
                    self.phase = Phase::Pasv;
                    Ok(Action::Send("PASV\r\n".to_owned()))
                }
            }

            Phase::Pasv => {
                if reply.code == 227 {
                    let port = parse_pasv_port(reply.first_line())
                        .map_err(|err| data_port_error(&self.address, err))?;

                    Ok(Action::ConnectData {
                        port,
                        encrypted: self.encrypted,
                    })
                } else {
                    Err(ftp_error(&self.address, reply.code))
                }
            }

            Phase::ProbeRest => {
                self.can_resume = reply.code == 350;
                self.phase = Phase::Retr;
                Ok(Action::Send(format!("RETR {}\r\n", self.path)))
            }

            Phase::Rest => {
                if reply.code == 350 {
                    self.can_resume = true;
                    self.phase = Phase::Retr;
                    Ok(Action::Send(format!("RETR {}\r\n", self.path)))
                } else {
                    Ok(Action::RestRefused)
                }
            }

            Phase::Retr => match reply.code {
                125 | 150 => Ok(Action::ReadyToRead {
                    size: self.size,
                    modified: self.modified.clone(),
                    can_resume: self.can_resume,
                    encrypted: self.encrypted,
                }),

                550 => {
                    self.phase = Phase::ProbeDirAfterRetr;
                    Ok(Action::Send(format!("CWD {}\r\n", self.path)))
                }

                code => Err(ftp_error(&self.address, code)),
            },

            Phase::ProbeDirAfterRetr => {
                if reply.code == 250 {
                    Err(Reason::IsAFolder.into())
                } else {
                    Err(Reason::NotThere { status: 550 }.into())
                }
            }
        }
    }

    pub(crate) fn on_tls_established(&mut self) -> Result<Action, Halt> {
        self.encrypted = true;
        self.phase = Phase::Pbsz;
        Ok(Action::Send("PBSZ 0\r\n".to_owned()))
    }

    pub(crate) fn on_tls_failed(&self, reason: Reason) -> Halt {
        if matches!(reason, Reason::NotTrusted { .. } | Reason::ProcessorTooOld) {
            return reason.into();
        }

        if self.tls_offered {
            Reason::TlsFailed {
                host: self.address.bare_host().to_owned(),
            }
            .into()
        } else {
            reason.into()
        }
    }

    pub(crate) fn on_data_connected(&mut self) -> Result<Action, Halt> {
        match self.goal {
            Goal::Retrieve { offset, .. } if offset > 0 => {
                self.phase = Phase::Rest;
                Ok(Action::Send(format!("REST {offset}\r\n")))
            }

            Goal::Retrieve {
                probe_rest: true, ..
            } if self.size.is_some() => {
                self.phase = Phase::ProbeRest;
                Ok(Action::Send("REST 0\r\n".to_owned()))
            }

            _ => {
                self.phase = Phase::Retr;
                Ok(Action::Send(format!("RETR {}\r\n", self.path)))
            }
        }
    }

    fn begin_login(&mut self) -> Result<Action, Halt> {
        let user = match &self.credentials {
            Credentials::Anonymous => "anonymous",

            Credentials::Named { user, .. } => {
                if !self.encrypted && !self.may_send_plain_sign_in {
                    return Err(Reason::PlainTextSignIn {
                        host: self.address.bare_host().to_owned(),
                    }
                    .into());
                }

                user.as_str()
            }
        };

        self.phase = Phase::User;
        Ok(Action::Send(format!("USER {user}\r\n")))
    }

    fn after_login(&mut self) -> Result<Action, Halt> {
        if !self.got_feat {
            self.phase = Phase::PostLoginFeat;
            Ok(Action::Send("FEAT\r\n".to_owned()))
        } else {
            self.after_feat()
        }
    }

    fn after_feat(&mut self) -> Result<Action, Halt> {
        if self.features.utf8 {
            self.phase = Phase::Utf8;
            Ok(Action::Send("OPTS UTF8 ON\r\n".to_owned()))
        } else {
            self.phase = Phase::TypeI;
            Ok(Action::Send("TYPE I\r\n".to_owned()))
        }
    }
}

fn has_forbidden(text: &str) -> bool {
    text.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0))
}

fn data_port_error(address: &Address, _err: DataPortError) -> Halt {
    Reason::Garbled {
        host: address.bare_host().to_owned(),
        what: Garbled::DataPort,
    }
    .into()
}

fn ftp_error(address: &Address, code: u16) -> Halt {
    let reason = match code {
        421 | 425 | 450 | 451 | 452 => Reason::ServerBusy { status: code },
        426 => Reason::ConnectionLost {
            host: address.bare_host().to_owned(),
        },
        530 | 532 | 553 => Reason::NotAllowed { status: code },
        550 => Reason::NotThere { status: code },
        500..=599 => Reason::ServerTrouble { status: code },
        _ => Reason::UnexpectedStatus { status: code },
    };

    reason.into()
}
