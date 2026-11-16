//! The player's session as the game sees it. All network and keychain work runs on worker
//! threads; the frame loop only polls channels (`Account::poll`, once per frame).

use std::sync::mpsc::{channel, Receiver, TryRecvError};

use super::api::{self, ApiError, Token, User};
use super::token;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No check started (QA scenes).
    Idle,
    /// Startup check running (keychain + GET /api/game/me).
    Checking,
    Online,
    /// Saved session, but tokigame.com can't be reached: play offline, online features off.
    Offline,
    /// The login screen is needed.
    LoggedOut,
}

enum Check {
    /// No saved session; whether the server answered at all.
    NoToken(Result<(), ApiError>),
    Valid(Token, User),
    /// 401 / banned: the saved token was deleted.
    Rejected(ApiError),
    /// Network error, timeout, 5xx, garbage: keep the token, play offline.
    Unreachable(Token, ApiError),
}

/// Seconds between silent reconnect attempts while offline.
const OFFLINE_RETRY: f64 = 60.0;

pub struct Account {
    pub status: Status,
    pub user: Option<User>,
    /// Why the login screen is showing / why we're offline.
    pub notice: Option<ApiError>,
    /// The server rejected the session mid-game: menus send the player to the login screen.
    pub kicked: bool,
    token: Option<Token>,
    rx: Option<(u64, Receiver<Check>)>,
    /// Bumped on login / logout so results of older checks are ignored.
    gen: u64,
    retry_at: f64,
}

impl Account {
    pub fn new() -> Account {
        Account { status: Status::Idle, user: None, notice: None, kicked: false, token: None, rx: None, gen: 0, retry_at: 0.0 }
    }

    /// Load the saved token and validate it (or ping the server if there is none).
    pub fn start_check(&mut self) {
        if self.rx.is_some() {
            return;
        }
        if matches!(self.status, Status::Idle | Status::LoggedOut) {
            self.status = Status::Checking;
        }
        let (tx, rx) = channel();
        let mem = self.token.clone();
        std::thread::spawn(move || {
            let r = match mem.or_else(token::load) {
                None => Check::NoToken(api::ping()),
                Some(t) => match api::me(&t) {
                    Ok(u) => Check::Valid(t, u),
                    Err(e @ (ApiError::Unauthorized | ApiError::Banned)) => {
                        token::delete();
                        Check::Rejected(e)
                    }
                    Err(e) => Check::Unreachable(t, e),
                },
            };
            let _ = tx.send(r);
        });
        self.rx = Some((self.gen, rx));
    }

    pub fn checking(&self) -> bool {
        self.rx.is_some()
    }

    /// Collect finished checks; retry quietly while offline. Returns true when the status changed.
    pub fn poll(&mut self, now: f64) -> bool {
        let mut changed = false;
        if let Some((gen, rx)) = &self.rx {
            let gen = *gen;
            match rx.try_recv() {
                Ok(r) => {
                    self.rx = None;
                    if gen == self.gen {
                        self.apply(r, now);
                        changed = true;
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.rx = None,
            }
        }
        if self.status == Status::Offline && self.rx.is_none() && now >= self.retry_at {
            self.start_check();
        }
        changed
    }

    fn apply(&mut self, r: Check, now: f64) {
        let was_in = matches!(self.status, Status::Online | Status::Offline);
        match r {
            Check::NoToken(res) => {
                self.token = None;
                self.user = None;
                self.status = Status::LoggedOut;
                self.notice = res.err();
            }
            Check::Valid(t, u) => {
                if self.status == Status::Offline {
                    elog!("[account] back online");
                }
                self.token = Some(t);
                self.user = Some(u);
                self.status = Status::Online;
                self.notice = None;
            }
            Check::Rejected(e) => {
                elog!("[account] saved session no longer valid");
                self.token = None;
                self.user = None;
                self.status = Status::LoggedOut;
                self.notice = Some(e);
                self.kicked = was_in;
            }
            Check::Unreachable(t, e) => {
                if self.status != Status::Offline {
                    elog!("[account] offline: {}", short(&e));
                }
                self.token = Some(t);
                self.status = Status::Offline;
                self.notice = Some(e);
                self.retry_at = now + OFFLINE_RETRY;
            }
        }
    }

    /// A login just succeeded (the token is already stored).
    pub fn logged_in(&mut self, t: Token, u: User) {
        self.gen += 1;
        self.rx = None;
        self.token = Some(t);
        self.user = Some(u);
        self.status = Status::Online;
        self.notice = None;
        self.kicked = false;
    }

    /// POST /api/game/logout (errors ignored) and forget the saved token.
    pub fn logout(&mut self) {
        self.gen += 1;
        self.rx = None;
        let t = self.token.take();
        self.user = None;
        self.status = Status::LoggedOut;
        self.notice = None;
        std::thread::spawn(move || {
            token::delete();
            if let Some(t) = t {
                let _ = api::logout(&t);
            }
        });
    }

    /// For online features: any request that gets a 401 calls this.
    #[allow(dead_code)]
    pub fn on_unauthorized(&mut self) {
        self.gen += 1;
        self.rx = None;
        self.token = None;
        self.user = None;
        self.status = Status::LoggedOut;
        self.notice = Some(ApiError::Unauthorized);
        self.kicked = true;
        std::thread::spawn(token::delete);
    }

    /// Whose offline queues (scores, favorites) a change goes into: the signed-in player, the
    /// saved session's player while offline (`saved_name`), nobody ("") when logged out.
    pub fn queue_owner(&self, saved_name: Option<&str>) -> String {
        let name = match self.status {
            Status::Online => self.user.as_ref().map(|u| u.username.as_str()),
            Status::Offline | Status::Checking => saved_name,
            Status::Idle | Status::LoggedOut => None,
        };
        name.map(|n| n.trim().to_lowercase()).unwrap_or_default()
    }

    /// The saved login whatever the status (only for keeping it out of bug reports).
    pub fn saved_token(&self) -> Option<&Token> {
        self.token.as_ref()
    }

    /// The bearer token for online features (None while offline or logged out).
    #[allow(dead_code)]
    pub fn token(&self) -> Option<&Token> {
        if self.status == Status::Online {
            self.token.as_ref()
        } else {
            None
        }
    }

    pub fn needs_login(&self) -> bool {
        self.status == Status::LoggedOut
    }
}

fn short(e: &ApiError) -> String {
    match e {
        ApiError::Network(m) | ApiError::BadResponse(m) => m.clone(),
        other => format!("{other:?}"),
    }
}

pub type LoginResult = Result<(Token, User), ApiError>;

/// POST /api/game/login on a worker thread; on success the token is stored before replying.
pub fn login_async(login: String, password: String) -> Receiver<LoginResult> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let r = api::login(login.trim(), &password);
        drop(password);
        let r = r.map(|ok| {
            match token::save(&ok.token) {
                Ok(place) => elog!("[account] logged in as {} (session kept in the {place})", ok.user.username),
                Err(e) => elog!("[account] logged in as {}, but the session couldn't be saved: {e}", ok.user.username),
            }
            (ok.token, ok.user)
        });
        let _ = tx.send(r);
    });
    rx
}

/// Is the server reachable? (login screen RETRY with no saved session)
pub fn ping_async() -> Receiver<Result<(), ApiError>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(api::ping());
    });
    rx
}

/// Open a URL in the default browser without blocking the frame.
pub fn open_in_browser(url: String) {
    std::thread::spawn(move || {
        if let Err(e) = webbrowser::open(&url) {
            elog!("[account] couldn't open the browser: {e}");
        }
    });
}
