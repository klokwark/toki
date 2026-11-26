//! Friends store shared by the FRIENDS screen and the song-select drawer: friends, requests,
//! the feed, presence, and the live events stream that keeps them current. The player's own
//! actions change the store at once and are reconciled with the server when the request ends.

use super::api::{self, ApiError, Token};
use super::live::{Live, LiveMsg};
use super::net::{poll, spawn, Job};
use super::session::{Account, Status};
use super::types::{self, iso_from_unix, now_unix, AddFriend, FeedItem, Friend, FriendEvent, Friends, Incoming, MapEvent, Outgoing, Presence};

/// Feed items kept in memory.
const FEED_MAX: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    /// Not logged in / offline.
    Off,
    Connecting,
    Live,
    /// Dropped; reconnecting soon.
    Retrying,
}

/// A toast for the player: (text, good news?).
pub type Note = (String, bool);

pub struct Social {
    pub friends: Option<Friends>,
    pub friends_err: Option<ApiError>,
    friends_job: Option<Job<Result<Friends, ApiError>>>,
    pub feed: Option<Vec<FeedItem>>,
    pub feed_err: Option<ApiError>,
    feed_job: Option<Job<Result<Vec<FeedItem>, ApiError>>>,
    add_job: Option<Job<Result<AddFriend, ApiError>>>,
    /// (request, what it was for the error toast)
    actions: Vec<(Job<Result<String, ApiError>>, &'static str)>,
    live: Option<Live>,
    live_key: u64,
    pub live_state: LiveState,
    /// `ctx.time` of the last live event (the drawer handle pulses).
    pub pulse_at: f64,
    /// Bumped whenever anything changes.
    pub rev: u64,
    /// For the toast layer.
    pub notes: Vec<Note>,
    /// The last add-friend attempt finished OK (screens clear their input).
    pub added: bool,
    /// Review decisions on the player's maps that arrived live: id -> (status, note). MY MAPS
    /// shows these over what it loaded.
    pub map_status: std::collections::HashMap<String, (String, String)>,
}

impl Social {
    pub fn new() -> Social {
        Social {
            friends: None,
            friends_err: None,
            friends_job: None,
            feed: None,
            feed_err: None,
            feed_job: None,
            add_job: None,
            actions: Vec::new(),
            live: None,
            live_key: 0,
            live_state: LiveState::Off,
            pulse_at: f64::MIN,
            rev: 0,
            notes: Vec::new(),
            added: false,
            map_status: std::collections::HashMap::new(),
        }
    }

    pub fn feed_loading(&self) -> bool {
        self.feed_job.is_some()
    }
    pub fn adding(&self) -> bool {
        self.add_job.is_some()
    }
    pub fn busy(&self) -> bool {
        !self.actions.is_empty() || self.add_job.is_some()
    }

    pub fn incoming_count(&self) -> usize {
        self.friends.as_ref().map(|f| f.incoming.len()).unwrap_or(0)
    }

    /// Fetch friends + feed (each only if not already on the way).
    pub fn reload(&mut self, token: Option<&Token>) {
        let Some(t) = token else { return };
        if self.friends_job.is_none() {
            let t = t.clone();
            self.friends_job = Some(spawn(move || types::friends(&t)));
        }
        if self.feed_job.is_none() {
            let t = t.clone();
            self.feed_job = Some(spawn(move || types::feed(&t)));
        }
    }

    /// First use: load once.
    pub fn ensure(&mut self, token: Option<&Token>) {
        if self.friends.is_none() && self.friends_err.is_none() && self.friends_job.is_none() {
            self.reload(token);
        }
    }

    pub fn poll(&mut self, account: &mut Account, now: f64) {
        if let Some(r) = poll(&mut self.friends_job) {
            match r {
                Ok(f) => {
                    self.friends = Some(f);
                    self.friends_err = None;
                }
                Err(e) => {
                    if e == ApiError::Unauthorized {
                        account.on_unauthorized();
                    }
                    self.friends_err = Some(e);
                }
            }
            self.rev += 1;
        }
        if let Some(r) = poll(&mut self.feed_job) {
            match r {
                Ok(f) => {
                    self.feed = Some(f);
                    self.feed_err = None;
                }
                Err(e) => self.feed_err = Some(e),
            }
            self.rev += 1;
        }
        if let Some(r) = poll(&mut self.add_job) {
            match r {
                Ok(a) => {
                    let who = a.username.clone();
                    self.notes.push(if a.status == "accepted" { (t!("core.social.friends_now", who = who), true) } else { (t!("core.social.request_sent", who = who), true) });
                    self.added = true;
                }
                Err(e) => self.notes.push((add_error(&e), false)),
            }
            self.reload(account.token());
            self.rev += 1;
        }
        let mut i = 0;
        while i < self.actions.len() {
            let (job, what) = self.actions.remove(i);
            let mut slot = Some(job);
            match poll(&mut slot) {
                None if slot.is_some() => {
                    self.actions.insert(i, (slot.unwrap(), what));
                    i += 1;
                }
                r => {
                    if let Some(Err(e)) = r {
                        // `what` is the action's message with an {error} slot.
                        self.notes.push((what.replace("{error}", &e.message()), false));
                    }
                    // Reconcile with the server either way.
                    self.reload(account.token());
                    self.rev += 1;
                }
            }
        }
        self.poll_live(account, now);
    }

    /// Keep the live stream running exactly while the session is online.
    fn poll_live(&mut self, account: &mut Account, now: f64) {
        let want = if account.status == Status::Online { account.token().map(|t| crate::util::hash_str(&api::bearer_of(t))) } else { None };
        match want {
            None => {
                if self.live.take().is_some() || self.live_state != LiveState::Off {
                    self.live_state = LiveState::Off;
                    self.rev += 1;
                }
                // Logged out: forget the other player's data.
                if matches!(account.status, Status::LoggedOut) && self.friends.is_some() {
                    *self = Social::new();
                }
                return;
            }
            Some(k) if k != self.live_key || self.live.is_none() => {
                if k != self.live_key {
                    // Another account: drop what we had.
                    if self.live_key != 0 {
                        let notes = std::mem::take(&mut self.notes);
                        *self = Social::new();
                        self.notes = notes;
                    }
                    self.live_key = k;
                }
                if self.live.is_none() {
                    if let Some(t) = account.token() {
                        self.live = Some(Live::start(t.clone()));
                        self.live_state = LiveState::Connecting;
                    }
                }
            }
            _ => {}
        }
        let mut msgs = Vec::new();
        if let Some(l) = &self.live {
            while let Some(m) = l.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                LiveMsg::Connected => {
                    self.live_state = LiveState::Live;
                    // Resync once, then rely on events.
                    let t = account.token().cloned();
                    self.friends_job = None;
                    self.feed_job = None;
                    self.reload(t.as_ref());
                }
                LiveMsg::Down(why, wait) => {
                    elog!("[live] {why}; retrying in {wait} s");
                    self.live_state = LiveState::Retrying;
                }
                LiveMsg::Unauthorized => {
                    self.live = None;
                    self.live_state = LiveState::Off;
                    account.on_unauthorized();
                }
                LiveMsg::Event(name, data) => {
                    if self.apply_event(&name, &data) {
                        self.pulse_at = now;
                    }
                }
            }
            self.rev += 1;
        }
    }

    /// Apply one live event. Returns true if the player should notice (handle pulse).
    pub fn apply_event(&mut self, name: &str, data: &str) -> bool {
        match name {
            "friend" => {
                let Ok(ev) = serde_json::from_str::<FriendEvent>(data) else { return false };
                self.apply_friend(ev)
            }
            "feed" => {
                let Ok(it) = serde_json::from_str::<FeedItem>(data) else { return false };
                if let Some(by) = it.beat_me_by.filter(|b| *b > 0) {
                    self.notes.push((t!("core.social.beat_you", who = &it.user.username, song = &it.song.title, by = types::thousands(by as u64)), false));
                }
                let feed = self.feed.get_or_insert_with(Vec::new);
                feed.insert(0, it);
                feed.truncate(FEED_MAX);
                true
            }
            "presence" => {
                let Ok(p) = serde_json::from_str::<Presence>(data) else { return false };
                if let Some(f) = self.friends.as_mut().and_then(|d| d.friends.iter_mut().find(|f| f.id == p.user_id)) {
                    f.online = p.online;
                }
                false
            }
            "map" => {
                let Ok(m) = serde_json::from_str::<MapEvent>(data) else { return false };
                if m.id.is_empty() {
                    return false;
                }
                let title = if m.title.trim().is_empty() { t!("core.social.your_map").to_string() } else { m.title.trim().to_string() };
                let note = m.note.trim();
                match m.status.as_str() {
                    "public" => self.notes.push((t!("core.social.map_live", title = &title), true)),
                    "rejected" if note.is_empty() => self.notes.push((t!("core.social.map_rejected", title = &title), false)),
                    "rejected" => self.notes.push((t!("core.social.map_rejected_note", title = &title, note = note), false)),
                    "suspended" => self.notes.push((t!("core.social.map_suspended", title = &title), false)),
                    "hidden" if note.is_empty() => self.notes.push((t!("core.social.map_hidden", title = &title), false)),
                    "hidden" => self.notes.push((t!("core.social.map_hidden_note", title = &title, note = note), false)),
                    _ => {}
                }
                self.map_status.insert(m.id, (m.status, m.note));
                true
            }
            _ => false, // hello / unknown
        }
    }

    fn apply_friend(&mut self, ev: FriendEvent) -> bool {
        let mine = ev.by == "me";
        let d = self.friends.get_or_insert_with(Friends::default);
        let u = ev.user.clone();
        let same = |name: &str, id: &str| (!u.username.is_empty() && name == u.username) || (!u.id.is_empty() && id == u.id);
        let fid = ev.friendship_id.clone();
        let as_friend = || Friend { id: u.id.clone(), username: u.username.clone(), image: u.image.clone(), display_name: u.display_name.clone(), online: false, last_played: None };
        match ev.kind.as_str() {
            "request" => {
                if mine {
                    d.outgoing.retain(|o| o.id != fid);
                    d.outgoing.insert(0, Outgoing { id: fid, created_at: iso_from_unix(now_unix()), to: u.clone() });
                } else {
                    d.incoming.retain(|o| o.id != fid);
                    d.incoming.insert(0, Incoming { id: fid, created_at: iso_from_unix(now_unix()), from: u.clone() });
                    self.notes.push((t!("core.social.request_in", who = &u.username), true));
                }
            }
            "accepted" => {
                d.incoming.retain(|o| o.id != fid && !same(&o.from.username, &o.from.id));
                d.outgoing.retain(|o| o.id != fid && !same(&o.to.username, &o.to.id));
                if !d.friends.iter().any(|f| same(&f.username, &f.id)) {
                    d.friends.insert(0, as_friend());
                }
                if !mine {
                    self.notes.push((t!("core.social.accepted", who = &u.username), true));
                }
            }
            "declined" | "cancelled" => {
                d.incoming.retain(|o| o.id != fid);
                d.outgoing.retain(|o| o.id != fid);
            }
            "removed" => {
                d.friends.retain(|f| !same(&f.username, &f.id));
            }
            _ => return false,
        }
        !mine
    }

    // ------------------------------------------------------------ own actions (optimistic)

    pub fn add(&mut self, target: &str, token: Option<&Token>) {
        let (Some(t), None) = (token.cloned(), &self.add_job) else { return };
        let target = target.trim().to_string();
        self.added = false;
        self.add_job = Some(spawn(move || types::add_friend(&target, &t)));
    }

    pub fn accept(&mut self, id: &str, token: Option<&Token>) {
        let Some(t) = token.cloned() else { return };
        if let Some(d) = self.friends.as_mut() {
            if let Some(pos) = d.incoming.iter().position(|r| r.id == id) {
                let r = d.incoming.remove(pos);
                d.friends.insert(0, Friend { id: r.from.id.clone(), username: r.from.username.clone(), image: r.from.image.clone(), display_name: r.from.display_name.clone(), online: false, last_played: None });
            }
        }
        let id = id.to_string();
        self.actions.push((spawn(move || types::answer_friend(&id, true, &t).map(|_| String::new())), t!("core.social.fail_accept")));
        self.rev += 1;
    }

    pub fn decline(&mut self, id: &str, token: Option<&Token>) {
        let Some(t) = token.cloned() else { return };
        if let Some(d) = self.friends.as_mut() {
            d.incoming.retain(|r| r.id != id);
        }
        let id = id.to_string();
        self.actions.push((spawn(move || types::answer_friend(&id, false, &t).map(|_| String::new())), t!("core.social.fail_decline")));
        self.rev += 1;
    }

    /// Cancel an outgoing request.
    pub fn cancel(&mut self, id: &str, token: Option<&Token>) {
        let Some(t) = token.cloned() else { return };
        if let Some(d) = self.friends.as_mut() {
            d.outgoing.retain(|r| r.id != id);
        }
        let id = id.to_string();
        self.actions.push((spawn(move || types::remove_friend(&id, &t).map(|_| String::new())), t!("core.social.fail_cancel")));
        self.rev += 1;
    }

    /// Unfriend (`friendship_id` from the profile's relationship).
    pub fn remove(&mut self, friendship_id: &str, username: &str, token: Option<&Token>) {
        let Some(t) = token.cloned() else { return };
        if let Some(d) = self.friends.as_mut() {
            d.friends.retain(|f| f.username != username);
        }
        let id = friendship_id.to_string();
        self.actions.push((spawn(move || types::remove_friend(&id, &t).map(|_| String::new())), t!("core.social.fail_remove")));
        self.rev += 1;
    }
}

pub fn add_error(e: &ApiError) -> String {
    match e.code() {
        Some("not_found") => t!("core.social.no_player").into(),
        Some("self") => t!("core.social.own_code").into(),
        Some("already_friends") => t!("core.social.already_friends").into(),
        Some("already_requested") => t!("core.social.already_requested").into(),
        _ => e.message(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn social() -> Social {
        let mut s = Social::new();
        s.friends = Some(Friends::default());
        s
    }

    #[test]
    fn friend_events() {
        let mut s = social();
        let req = r#"{"type":"request","by":"them","friendshipId":"f1","user":{"id":"u2","username":"vexa","displayName":"Vexa","image":null}}"#;
        assert!(s.apply_event("friend", req));
        assert_eq!(s.incoming_count(), 1);
        assert_eq!(s.notes.len(), 1);
        // Accepted on another device: silent, moves to friends.
        let acc = r#"{"type":"accepted","by":"me","friendshipId":"f1","user":{"id":"u2","username":"vexa"}}"#;
        assert!(!s.apply_event("friend", acc));
        assert_eq!(s.incoming_count(), 0);
        assert_eq!(s.friends.as_ref().unwrap().friends.len(), 1);
        assert_eq!(s.notes.len(), 1);
        // Presence flips the dot.
        s.apply_event("presence", r#"{"userId":"u2","online":true}"#);
        assert!(s.friends.as_ref().unwrap().friends[0].online);
        // Removed.
        s.apply_event("friend", r#"{"type":"removed","by":"them","friendshipId":"f1","user":{"id":"u2","username":"vexa"}}"#);
        assert!(s.friends.as_ref().unwrap().friends.is_empty());
        // Outgoing request from the website, then they accept: toast.
        s.apply_event("friend", r#"{"type":"request","by":"me","friendshipId":"f9","user":{"id":"u9","username":"kai"}}"#);
        assert_eq!(s.friends.as_ref().unwrap().outgoing.len(), 1);
        s.apply_event("friend", r#"{"type":"accepted","by":"them","friendshipId":"f9","user":{"id":"u9","username":"kai"}}"#);
        assert!(s.friends.as_ref().unwrap().outgoing.is_empty());
        assert!(s.notes.last().unwrap().0.contains("accepted"));
    }

    #[test]
    fn feed_events() {
        let mut s = social();
        let it = r#"{"user":{"username":"mo"},"song":{"title":"Hope","slug":"retrovision-hope"},"difficulty":"hard","score":512000,"grade":"S","beatMeBy":12340,"createdAt":"2026-11-16T08:00:00Z"}"#;
        assert!(s.apply_event("feed", it));
        assert_eq!(s.feed.as_ref().unwrap().len(), 1);
        assert_eq!(s.notes[0].0, "@mo beat your score on Hope (+12,340)");
        assert!(!s.apply_event("feed", "not json"));
        assert!(!s.apply_event("hello", r#"{"userId":"u1"}"#));
    }

    #[test]
    fn map_review_events_toast_and_update_status() {
        let mut s = Social::new();
        assert!(s.apply_event("map", r#"{"id":"m1","title":"Night Drive","status":"public","note":null}"#));
        assert_eq!(s.notes.pop(), Some(("Your map Night Drive is live!".to_string(), true)));
        assert!(s.apply_event("map", r#"{"id":"m2","title":"Glass","status":"rejected","note":"credit missing"}"#));
        assert_eq!(s.notes.pop(), Some(("Glass was rejected: credit missing".to_string(), false)));
        assert!(s.apply_event("map", r#"{"id":"m2","title":"Glass","status":"pending","note":null}"#));
        assert!(s.notes.is_empty(), "back in review: no toast");
        assert!(s.apply_event("map", r#"{"id":"m3","title":"Beat","status":"suspended","note":"A rights holder filed a notice."}"#));
        assert_eq!(s.notes.pop(), Some(("Beat was suspended after a copyright notice".to_string(), false)));
        assert_eq!(s.map_status.get("m3").map(|x| x.0.as_str()), Some("suspended"));
        assert_eq!(s.map_status.get("m2"), Some(&("pending".to_string(), String::new())));
        assert!(!s.apply_event("map", "{}"));
    }
}
