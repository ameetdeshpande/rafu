//! One transient broker per Ensemble. Only explicitly prepared, live terminal
//! clients can participate. The UI is the only writer of edges and permissions.
use eframe::egui::{self, Context};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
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
}
impl Message {
    fn status(&self) -> Value {
        json!({"id":self.id,"from":self.from,"to":self.to,"reply_to":self.reply,"state":format!("{:?}",self.state)})
    }
}
#[derive(Default)]
struct Broker {
    next: u64,
    control: Control,
    peers: BTreeMap<u64, String>,
    edges: BTreeSet<(u64, u64)>,
    messages: Vec<Message>,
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
        self.peers.remove(&id);
        self.edges.retain(|(a, b)| *a != id && *b != id);
        self.expire(Instant::now());
    }
    fn expire(&mut self, now: Instant) {
        for m in &mut self.messages {
            if m.state.active()
                && (self.control == Control::Off
                    || now >= m.expires
                    || !self.edges.contains(&pair(m.from, m.to)))
            {
                m.state = State::Failed;
                m.text.clear();
            }
        }
    }
    fn toggle(&mut self, a: u64, b: u64) {
        let edge = pair(a, b);
        if !self.edges.remove(&edge)
            && a != b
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
                self.next += 1;
                let m = Message {
                    id: self.next,
                    from: me,
                    to,
                    key: key.into(),
                    fetched: false,
                    text: text.into(),
                    reply,
                    state: if self.control == Control::Allow {
                        State::Approved
                    } else {
                        State::Pending
                    },
                    expires: Instant::now() + Duration::from_secs(120),
                };
                let result = m.status();
                self.messages.push(m);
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
                Ok(m.status())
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
        ui.label("Prepare links in Agents before launch. Connect two ready terminals here. Allow skips review for new messages in this Ensemble.");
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
            ui.label("Ask the recipient to check its Rafu inbox. Approved messages do not wake a model. Delivered means the client acknowledged the ID.");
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
                if m.state.active() {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                    ui.group(|ui| {
                        ui.monospace(&m.text);
                    });
                    if m.state == State::Approved {
                        let step = if m.fetched {
                            "Waiting for acknowledgement"
                        } else {
                            "Waiting for pickup"
                        };
                        let remaining = m
                            .expires
                            .saturating_duration_since(Instant::now())
                            .as_secs();
                        ui.label(format!("{step} · {remaining} s left"));
                    }
                    if m.state == State::Pending {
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
