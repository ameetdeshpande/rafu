//! One transient broker per Ensemble. Only explicitly prepared, live terminal
//! clients can participate. The UI is the only writer of edges and permissions.
use eframe::egui::{self, Context};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
mod grok;
mod transport;
pub use transport::{Endpoint, stdio};

#[derive(Default, PartialEq, Copy, Clone, Debug)]
enum Control {
    Off,
    #[default]
    Ask,
    Allow,
}
#[derive(PartialEq, Copy, Clone, Debug)]
enum State {
    Pending,
    Denied,
    Approved,
    Delivered,
    Failed,
}
impl State {
    fn active(self) -> bool {
        matches!(self, Self::Pending | Self::Approved)
    }
}
/// Only routing and receipt metadata may leave the broker for an Ensemble arrow.
#[derive(PartialEq, Eq, Copy, Clone, Debug)]
pub struct Activity {
    pub from: u64,
    pub to: u64,
    pub status: &'static str,
    pub active: bool,
    pub reply: bool,
}
struct Message {
    id: u64,
    from: u64,
    to: u64,
    key: String,
    text: String,
    reply: Option<u64>,
    state: State,
    expires: Instant,
    fetched: bool,
    signaled: bool,
    review_chain: bool,
    visible_on_link: bool,
    failure: Option<&'static str>,
}
impl Message {
    fn status(&self) -> Value {
        json!({"id":self.id,"from":self.from,"to":self.to,"reply_to":self.reply,"state":format!("{:?}",self.state),"failure":self.failure})
    }
}
#[derive(Default)]
struct Broker {
    next: u64,
    control: Control,
    peers: BTreeMap<u64, String>,
    edges: BTreeSet<(u64, u64)>,
    messages: Vec<Message>,
    // Only explicitly opted-in Claude sessions have a channel. The writer
    // receives envelope IDs only, with at most one signal per record.
    channels: BTreeMap<u64, std::sync::mpsc::Sender<u64>>,
    discovered: BTreeSet<u64>,
    armed: BTreeSet<u64>,
}
fn pair(a: u64, b: u64) -> (u64, u64) {
    (a.min(b), a.max(b))
}
impl Broker {
    fn register(&mut self, name: String) -> u64 {
        self.next += 1;
        self.peers.insert(self.next, name);
        self.next
    }
    fn remove(&mut self, id: u64) {
        self.channels.remove(&id);
        self.discovered.remove(&id);
        self.armed.remove(&id);
        self.peers.remove(&id);
        self.edges.retain(|(a, b)| *a != id && *b != id);
        self.expire(Instant::now());
    }
    fn expire(&mut self, now: Instant) {
        let mut changed = BTreeSet::new();
        for m in &mut self.messages {
            if self.control == Control::Off {
                m.visible_on_link = false;
            }
            if m.state.active()
                && (self.control == Control::Off
                    || now >= m.expires
                    || !self.edges.contains(&pair(m.from, m.to)))
            {
                m.failure = Some(if self.control == Control::Off {
                    "Messaging off"
                } else if now >= m.expires {
                    "Timed out"
                } else {
                    "Link closed"
                });
                m.state = State::Failed;
                m.text.clear();
                changed.insert(m.to);
            }
        }
        for to in changed {
            self.notify_next(to);
        }
    }

    fn notify_next(&mut self, to: u64) {
        if !self.armed.contains(&to) {
            return;
        }
        // One outstanding envelope per recipient. While Claude is busy it
        // owns turn scheduling. No input, prompt parsing or synthetic Enter.
        if let Some(m) = self
            .messages
            .iter_mut()
            .find(|m| m.to == to && m.state == State::Approved)
            && !m.signaled
            && !m.fetched
        {
            if self
                .channels
                .get(&to)
                .is_some_and(|writer| writer.send(m.id).is_ok())
            {
                m.signaled = true;
            } else {
                self.armed.remove(&to);
            }
        }
    }

    fn valid_notice(&mut self, to: u64, id: u64) -> bool {
        self.expire(Instant::now());
        self.armed.contains(&to)
            && self.messages.iter().any(|m| {
                m.id == id && m.to == to && m.state == State::Approved && m.signaled && !m.fetched
            })
    }

    // A server cannot distinguish a human prompt from a model beginning
    // another unsolicited turn. After waking, only the first direct reply
    // to a request may auto-return. Require review for further sends.
    fn chain_review(&self, me: u64, to: u64, reply: Option<u64>) -> bool {
        if !self.channels.contains_key(&me) {
            return false;
        }
        let woke = self.messages.iter().any(|m| m.to == me && m.signaled);
        if !woke {
            return false;
        }
        let Some(parent) = reply else {
            return true;
        };
        !self.messages.iter().any(|m| {
            m.id == parent
                && m.to == me
                && m.from == to
                && m.reply.is_none()
                && m.state == State::Delivered
        }) || self
            .messages
            .iter()
            .any(|m| m.reply == reply && m.from == me)
    }
    fn toggle(&mut self, a: u64, b: u64) {
        let edge = pair(a, b);
        if self.edges.remove(&edge) {
            // Keep receipts and retry keys, but never draw an old conversation
            // when the user starts a new link between the same two sessions.
            for m in &mut self.messages {
                if pair(m.from, m.to) == edge {
                    m.visible_on_link = false;
                }
            }
        } else if a != b
            && self.peers.contains_key(&a)
            && self.peers.contains_key(&b)
            && self.edges.len() < 200
        {
            self.edges.insert(edge);
        }
        self.expire(Instant::now());
    }
    fn decide(&mut self, id: u64, approve: bool) {
        self.expire(Instant::now());
        if let Some(m) = self
            .messages
            .iter_mut()
            .find(|m| m.id == id && m.state == State::Pending)
        {
            m.state = if approve {
                State::Approved
            } else {
                m.text.clear();
                State::Denied
            };
            let to = m.to;
            self.notify_next(to);
        }
    }
    fn call(&mut self, me: u64, name: &str, args: &Value) -> Result<Value, &'static str> {
        self.expire(Instant::now());
        if !self.peers.contains_key(&me) {
            return Err("Session ended");
        }
        match name {
            "list_connections" => Ok(
                json!({"self":me,"peers":self.peers.iter().filter(|(id,_)|self.edges.contains(&pair(me,**id))).map(|(id,n)|json!({"id":id,"label":n})).collect::<Vec<_>>(),"control":format!("{:?}",self.control)}),
            ),
            "message_status" => self
                .messages
                .iter()
                .find(|m| m.from == me && Some(m.id) == args["id"].as_u64())
                .map(Message::status)
                .ok_or("Unknown message"),
            "send_message" => {
                let to = args["to"].as_u64().ok_or("Choose a connected terminal")?;
                let key = args["key"]
                    .as_str()
                    .filter(|k| !k.is_empty() && k.len() <= 80 && !k.contains(char::is_control))
                    .ok_or("Supply a unique retry key up to 80 bytes")?;
                if let Some(m) = self.messages.iter().find(|m| m.from == me && m.key == key) {
                    return if m.to == to {
                        Ok(m.status())
                    } else {
                        Err("Retry key belongs to another recipient")
                    };
                }
                if self.control == Control::Off || !self.edges.contains(&pair(me, to)) {
                    return Err("Messaging off or disconnected");
                }
                let text =
                    args["text"]
                        .as_str()
                        .filter(|s| {
                            !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(|c| {
                                c.is_control() && !matches!(c, '\n' | '\t')
                                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            })
                        })
                        .ok_or("Send 1–4096 bytes of plain text")?;
                let reply = if args["reply_to"].is_null() {
                    None
                } else {
                    let id = args["reply_to"].as_u64().ok_or("Invalid reply")?;
                    if !self.messages.iter().any(|m| {
                        m.id == id && m.to == me && m.from == to && m.state == State::Delivered
                    }) {
                        return Err("Reply requires a delivered message from this peer");
                    }
                    Some(id)
                };
                if self.messages.len() >= 256
                    || self
                        .messages
                        .iter()
                        .filter(|m| m.to == to && m.state.active())
                        .count()
                        >= 16
                {
                    return Err("Ensemble message limit reached");
                }
                let review_chain =
                    self.control == Control::Allow && self.chain_review(me, to, reply);
                self.next += 1;
                let m = Message {
                    id: self.next,
                    from: me,
                    to,
                    key: key.into(),
                    fetched: false,
                    signaled: false,
                    review_chain,
                    visible_on_link: true,
                    failure: None,
                    text: text.into(),
                    reply,
                    state: if self.control == Control::Allow && !review_chain {
                        State::Approved
                    } else {
                        State::Pending
                    },
                    expires: Instant::now() + Duration::from_secs(120),
                };
                let result = m.status();
                self.messages.push(m);
                self.notify_next(to);
                Ok(result)
            }
            // The receiver explicitly acknowledges the envelope after fetching it.
            // A lost response leaves the same ID available to retry.
            "receive_message" => {
                if let Some(m) = self
                    .messages
                    .iter_mut()
                    .find(|m| m.to == me && m.state == State::Approved)
                {
                    // A delayed notice can never fetch the next item by mistake.
                    if let Some(requested) = args.get("id")
                        && requested.as_u64() != Some(m.id)
                    {
                        return Ok(Value::Null);
                    }
                    m.fetched = true;
                    let mut value = m.status();
                    value["text"] = json!(m.text);
                    Ok(value)
                } else {
                    Ok(Value::Null)
                }
            }
            "ack_message" => {
                let m = self
                    .messages
                    .iter_mut()
                    .find(|m| {
                        m.to == me
                            && Some(m.id) == args["id"].as_u64()
                            && m.fetched
                            && matches!(m.state, State::Approved | State::Delivered)
                    })
                    .ok_or("Message unavailable")?;
                m.state = State::Delivered;
                m.text.clear();
                let status = m.status();
                self.notify_next(me);
                Ok(status)
            }
            _ => Err("Unknown tool"),
        }
    }
}

#[derive(Default)]
pub struct Hub(Arc<Mutex<Broker>>);
impl Hub {
    /// Count active envelopes without exposing message text on other pages.
    pub fn waiting(&self) -> (usize, usize) {
        let mut b = self.0.lock().unwrap();
        b.expire(Instant::now());
        let mut review = 0;
        let mut pickup = 0;
        for m in &b.messages {
            match m.state {
                State::Pending => review += 1,
                State::Approved => pickup += 1,
                _ => {}
            }
        }
        (review, pickup)
    }
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.waiting().0
    }
    pub fn readiness(&self, id: u64) -> &'static str {
        let b = self.0.lock().unwrap();
        if !b.peers.contains_key(&id) {
            "Offline"
        } else if !b.discovered.contains(&id) {
            "MCP connecting"
        } else if b.armed.contains(&id) {
            "MCP · wake requested"
        } else {
            "MCP · inbox only"
        }
    }
    pub fn messaging_enabled(&self) -> bool {
        self.0.lock().unwrap().control != Control::Off
    }
    pub fn ready(&self, a: u64, b: u64) -> bool {
        let broker = self.0.lock().unwrap();
        a != b && broker.discovered.contains(&a) && broker.discovered.contains(&b)
    }
    pub fn activity(&self, a: u64, b: u64) -> Option<Activity> {
        let mut broker = self.0.lock().unwrap();
        let edge = pair(a, b);
        if !broker.edges.contains(&edge) {
            return None;
        }
        broker.expire(Instant::now());
        // max_by_key picks the last equal key. Preserve the newest direction
        // after acknowledgement, giving outstanding requests priority.
        let m = broker
            .messages
            .iter()
            .filter(|m| m.visible_on_link && pair(m.from, m.to) == edge)
            .max_by_key(|m| m.state.active())?;
        Some(Activity {
            from: m.from,
            to: m.to,
            status: match m.state {
                State::Pending => "Needs approval",
                State::Approved => "Awaiting receipt",
                State::Delivered => "Delivered",
                State::Denied => "Denied",
                State::Failed => m.failure.unwrap_or("Failed"),
            },
            active: m.state.active(),
            reply: m.reply.is_some(),
        })
    }
    pub fn connected(&self, a: u64, b: u64) -> bool {
        self.0.lock().unwrap().edges.contains(&pair(a, b))
    }
    pub fn toggle(&self, a: u64, b: u64) {
        self.0.lock().unwrap().toggle(a, b);
    }
    pub fn show(&self, ui: &mut egui::Ui, peers: &[(usize, u64)]) -> Option<(usize, usize)> {
        let mut b = self.0.lock().unwrap();
        b.expire(Instant::now());
        let mut toggle = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Live links · Agent control");
            for c in [Control::Off, Control::Ask, Control::Allow] {
                ui.selectable_value(&mut b.control, c, format!("{c:?}"));
            }
        });
        b.expire(Instant::now());
        ui.label("Rafu MCP · Prepare links in Agents before starting Claude Code, Codex or Grok Build. Connect two ready terminals here. Allow permits a request and a direct reply. After a wake, further sends need review.");
        if !b.channels.is_empty() {
            ui.label("Wake requested means Claude listed Rafu’s tools. It does not confirm channel consent. If Claude reports no server named rafu, check /mcp and ask it to call list_connections. Delivered confirms receipt.");
        }
        if peers.len() >= 2 {
            for &(i, a) in peers {
                ui.menu_button(
                    format!(
                        "Terminal {} · {}  /  Links",
                        i + 1,
                        b.peers.get(&a).map_or("closed", String::as_str)
                    ),
                    |ui| {
                        for &(j, z) in peers {
                            if i == j {
                                continue;
                            }
                            let action = if b.edges.contains(&pair(a, z)) {
                                "Disconnect"
                            } else {
                                "Connect"
                            };
                            if ui
                                .button(format!(
                                    "{action} · Terminal {} · {}",
                                    j + 1,
                                    b.peers.get(&z).map_or("closed", String::as_str)
                                ))
                                .clicked()
                            {
                                toggle = Some((i, j));
                                ui.close();
                            }
                        }
                    },
                );
            }
        }
        if !b.messages.is_empty() {
            ui.label("Claude schedules channel alerts. If pickup stalls, check channel consent or ask the recipient to check its inbox. Delivered means the client acknowledged the ID.");
        }
        let mut decision = None;
        for m in b.messages.iter().rev() {
            ui.push_id(m.id, |ui| {
                let who = |id| {
                    format!(
                        "#{} {}",
                        id,
                        b.peers.get(&id).map_or("closed", String::as_str)
                    )
                };
                ui.strong(format!(
                    "Message {} · {} to {} · {:?}{}",
                    m.id,
                    who(m.from),
                    who(m.to),
                    m.state,
                    m.reply
                        .map(|id| format!(" · reply to {id}"))
                        .unwrap_or_default()
                ));
                if let Some(reason) = m.failure {
                    ui.small(format!(
                        "{reason}. Recheck the connection and send a new request with a new key."
                    ));
                }
                if m.state.active() {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                    ui.group(|ui| {
                        ui.monospace(&m.text);
                    });
                    if m.state == State::Approved {
                        let step = if m.fetched {
                            "Waiting for acknowledgement"
                        } else {
                            if m.signaled {
                                "Wake queued · waiting for Claude"
                            } else if b.channels.contains_key(&m.to) {
                                "Queued · waiting for channel or earlier receipt"
                            } else {
                                "Waiting for manual pickup"
                            }
                        };
                        let remaining = m
                            .expires
                            .saturating_duration_since(Instant::now())
                            .as_secs();
                        ui.label(format!("{step} · {remaining} s left"));
                    }
                    if m.state == State::Pending {
                        if m.review_chain {
                            ui.small("Review required to prevent an automatic reply loop.");
                        }
                        ui.horizontal(|ui| {
                            if ui.button("Deny").clicked() {
                                decision = Some((m.id, false));
                            }
                            if ui.button("Approve once").clicked() {
                                decision = Some((m.id, true));
                            }
                        });
                    }
                }
            });
        }
        if let Some((id, approve)) = decision {
            b.decide(id, approve);
        }
        toggle
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    fn pair_hub() -> (Hub, u64, u64) {
        let hub = Hub::default();
        let mut broker = hub.0.lock().unwrap();
        let a = broker.register("Builder".into());
        let b = broker.register("Tester".into());
        broker.toggle(a, b);
        broker.discovered.insert(a);
        drop(broker);
        assert!(!hub.ready(a, b));
        hub.0.lock().unwrap().discovered.insert(b);
        assert!(hub.ready(a, b));
        assert_eq!(hub.activity(a, b), None);
        (hub, a, b)
    }

    fn send(hub: &Hub, from: u64, to: u64, key: &str, reply: Option<u64>) -> u64 {
        let args = json!({"to":to, "text":"test", "key":key, "reply_to":reply});
        hub.0
            .lock()
            .unwrap()
            .call(from, "send_message", &args)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    }

    #[test]
    fn receipt_and_reply_keep_actual_direction() {
        let (hub, a, b) = pair_hub();
        let id = send(&hub, a, b, "request", None);
        assert_eq!(
            hub.activity(b, a),
            Some(Activity {
                from: a,
                to: b,
                status: "Needs approval",
                active: true,
                reply: false
            })
        );
        hub.0.lock().unwrap().decide(id, true);
        let receive = |peer, id| {
            let mut broker = hub.0.lock().unwrap();
            for tool in ["receive_message", "ack_message"] {
                broker.call(peer, tool, &json!({"id":id})).unwrap();
            }
        };
        assert_eq!(hub.activity(a, b).unwrap().status, "Awaiting receipt");
        receive(b, id);
        assert_eq!(hub.activity(a, b).unwrap().status, "Delivered");
        hub.0.lock().unwrap().control = Control::Allow;
        let reply = send(&hub, b, a, "reply", Some(id));
        assert_eq!(hub.activity(a, b).unwrap().from, b);
        receive(a, reply);
        assert_eq!(
            hub.activity(a, b),
            Some(Activity {
                from: b,
                to: a,
                status: "Delivered",
                active: false,
                reply: true
            })
        );
        hub.0.lock().unwrap().remove(b);
        assert!(!hub.ready(a, b));
        assert_eq!(hub.activity(a, b), None);
    }

    #[test]
    fn active_precedence_expiry_and_reconnect_preserve_audit_only() {
        let (hub, a, b) = pair_hub();
        send(&hub, a, b, "first", None);
        let second = send(&hub, b, a, "second", None);
        assert_eq!(hub.activity(a, b).unwrap().from, b);
        hub.0.lock().unwrap().decide(second, false);
        assert_eq!(hub.activity(a, b).unwrap().from, a);
        hub.0.lock().unwrap().messages[0].expires = Instant::now();
        assert_eq!(hub.activity(a, b).unwrap().status, "Denied");
        hub.toggle(b, a);
        hub.toggle(a, b);
        assert_eq!(send(&hub, b, a, "second", None), second);
        assert_eq!(hub.activity(a, b), None);
        send(&hub, b, a, "third", None);
        hub.0.lock().unwrap().messages[2].expires = Instant::now();
        assert_eq!(hub.activity(a, b).unwrap().status, "Timed out");
        hub.0.lock().unwrap().control = Control::Off;
        assert_eq!(hub.activity(a, b), None);
        hub.0.lock().unwrap().control = Control::Ask;
        assert_eq!(hub.activity(a, b), None);
    }
}
