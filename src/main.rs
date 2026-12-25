//! Modern Discord webhook client built with Rune.
//! Start from `examples/hello`: one state struct, declarative `view`, and headless scenes.
//! Run interactively: `cargo run`
//! Render headless:   `cargo run -- --snap target/connect.png`
//!                    `cargo run -- --snap target/connected.png --scene chat`

#![forbid(unsafe_code)]

use rune::tok::{TextStyle, radius};
use rune::{
    AppSpec, Color, Cursor, Cx, El, LiveRegion, ScrollSpec, Shape, TextEdit, Tx, Waker, canvas,
    col, el, oklch, oklcha, row, text, text_input,
};
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use ureq::Agent;

const WEBHOOK_PREFIX: &str = "https://discord.com/api/webhooks/";
const DISCORD_MAX_CHARS: usize = 2000;

#[derive(Clone, Debug)]
struct WebhookInfo {
    id: String,
    name: String,
    url: String,
}

#[derive(Clone, Debug)]
enum Delivery {
    Sending,
    Sent(u16),
    Failed(String),
}

#[derive(Clone, Debug)]
struct MessageEntry {
    seq: u64,
    content: String,
    username: String,
    delivery: Delivery,
}

enum BgEvent {
    Connected {
        attempt: u64,
        result: Result<WebhookInfo, String>,
    },
    Sent {
        seq: u64,
        delivery: Delivery,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Connect,
    Connected,
}

struct State {
    dark: bool,
    screen: Screen,
    url_input: TextEdit,
    reveal_url: bool,
    connecting: bool,
    connect_attempt: u64,
    error: Option<String>,
    webhook: Option<WebhookInfo>,
    message_input: TextEdit,
    messages: Vec<MessageEntry>,
    next_seq: u64,
    tx_bg: Sender<BgEvent>,
    rx_bg: Receiver<BgEvent>,
    waker: Option<Waker>,
}

impl Default for State {
    fn default() -> Self {
        let (tx_bg, rx_bg) = mpsc::channel();
        Self {
            dark: true,
            screen: Screen::Connect,
            url_input: TextEdit::default(),
            reveal_url: false,
            connecting: false,
            connect_attempt: 0,
            error: None,
            webhook: None,
            message_input: TextEdit::default(),
            messages: Vec::new(),
            next_seq: 1,
            tx_bg,
            rx_bg,
            waker: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    surface: Color,
    surface_alt: Color,
    input_bg: Color,
    border: Color,
    border_strong: Color,
    text: Color,
    text_muted: Color,
    text_dim: Color,
    accent: Color,
    accent_hover: Color,
    accent_press: Color,
    accent_text: Color,
    success: Color,
    success_soft: Color,
    warning: Color,
    danger: Color,
    danger_soft: Color,
    hover: Color,
    press: Color,
    shadow: Color,
    shadow_soft: Color,
    bubble_out: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: Color::srgb(0x0E1016),
            surface: Color::srgb(0x161923),
            surface_alt: Color::srgb(0x1C202D),
            input_bg: Color::srgb(0x10131B),
            border: oklcha(1.0, 0.0, 0.0, 0.08),
            border_strong: oklcha(1.0, 0.0, 0.0, 0.14),
            text: oklch(0.955, 0.005, 265.0),
            text_muted: oklch(0.70, 0.015, 265.0),
            text_dim: oklch(0.54, 0.015, 265.0),
            accent: Color::srgb(0x5865F2),
            accent_hover: Color::srgb(0x6974F6),
            accent_press: Color::srgb(0x4752C4),
            accent_text: Color::srgb(0xFFFFFF),
            success: Color::srgb(0x2DC770),
            success_soft: Color::srgb(0x2DC770).alpha(0.14),
            warning: Color::srgb(0xF0B232),
            danger: Color::srgb(0xF2555A),
            danger_soft: Color::srgb(0xF2555A).alpha(0.14),
            hover: oklcha(1.0, 0.0, 0.0, 0.05),
            press: oklcha(1.0, 0.0, 0.0, 0.09),
            shadow: oklcha(0.0, 0.0, 0.0, 0.45),
            shadow_soft: oklcha(0.0, 0.0, 0.0, 0.28),
            bubble_out: Color::srgb(0x1D2234),
        }
    } else {
        Palette {
            bg: Color::srgb(0xF3F5FA),
            surface: Color::srgb(0xFFFFFF),
            surface_alt: Color::srgb(0xF7F8FC),
            input_bg: Color::srgb(0xF8F9FD),
            border: oklcha(0.2, 0.02, 265.0, 0.10),
            border_strong: oklcha(0.2, 0.02, 265.0, 0.18),
            text: Color::srgb(0x131722),
            text_muted: Color::srgb(0x4E576A),
            text_dim: Color::srgb(0x768096),
            accent: Color::srgb(0x5865F2),
            accent_hover: Color::srgb(0x4B57E0),
            accent_press: Color::srgb(0x3F4BC4),
            accent_text: Color::srgb(0xFFFFFF),
            success: Color::srgb(0x1D9A55),
            success_soft: Color::srgb(0x1D9A55).alpha(0.12),
            warning: Color::srgb(0xB87900),
            danger: Color::srgb(0xD9383E),
            danger_soft: Color::srgb(0xD9383E).alpha(0.10),
            hover: oklcha(0.2, 0.02, 265.0, 0.06),
            press: oklcha(0.2, 0.02, 265.0, 0.10),
            shadow: oklcha(0.2, 0.03, 265.0, 0.12),
            shadow_soft: oklcha(0.2, 0.03, 265.0, 0.06),
            bubble_out: Color::srgb(0xEEF0FF),
        }
    }
}

fn http_agent() -> Agent {
    let config = ureq::config::Config::builder()
        .http_status_as_error(false)
        .build();
    Agent::new_with_config(config)
}

fn connect_webhook(s: &mut State, tx: &mut Tx) {
    let url = s.url_input.text.trim().to_owned();
    if url.is_empty() || !url.contains(WEBHOOK_PREFIX) {
        s.connecting = false;
        s.error = Some("not a discord webhook try again".into());
        tx.announce("Not a Discord webhook URL", LiveRegion::Assertive);
        return;
    }

    s.error = None;
    s.connecting = true;
    s.connect_attempt = s.connect_attempt.wrapping_add(1);
    let attempt = s.connect_attempt;
    let sender = s.tx_bg.clone();
    let waker = s.waker.clone();

    thread::spawn(move || {
        let agent = http_agent();
        let result = (|| -> Result<WebhookInfo, String> {
            let body = agent
                .get(&url)
                .call()
                .and_then(|mut r| r.body_mut().read_to_string())
                .map_err(|_| "cant connect try again (check your webhook link)".to_string())?;
            let json: Value = serde_json::from_str(&body)
                .map_err(|_| "cant connect try again (check your webhook link)".to_string())?;
            let id_val = json
                .get("id")
                .ok_or_else(|| "cant connect try again (check your webhook link)".to_string())?;
            if id_val == &json!(0) {
                return Err("cant connect try again (check your webhook link)".into());
            }
            let id = id_val
                .as_str()
                .ok_or_else(|| "cant connect try again (check your webhook link)".to_string())?
                .to_owned();
            let name = json
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "cant connect try again (check your webhook link)".to_string())?
                .to_owned();
            Ok(WebhookInfo { id, name, url })
        })();

        let _ = sender.send(BgEvent::Connected { attempt, result });
        if let Some(w) = waker {
            w();
        }
    });
}

fn send_message(s: &mut State, tx: &mut Tx) {
    let Some(webhook) = s.webhook.clone() else {
        return;
    };
    let content = s.message_input.text.trim_end_matches(['\r', '\n']).to_owned();
    if content.is_empty() {
        return;
    }

    let seq = s.next_seq;
    s.next_seq += 1;
    let username = format!("{} | webhooktool", webhook.name);
    s.message_input.replace_text("");
    s.messages.push(MessageEntry {
        seq,
        content: content.clone(),
        username: username.clone(),
        delivery: Delivery::Sending,
    });
    tx.announce("Sending message", LiveRegion::Polite);

    let sender = s.tx_bg.clone();
    let waker = s.waker.clone();
    thread::spawn(move || {
        let agent = http_agent();
        let payload = json!({
            "content": content,
            "username": username,
        });
        let delivery = match agent.post(&webhook.url).send_json(&payload) {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if (200..300).contains(&code) {
                    Delivery::Sent(code)
                } else {
                    Delivery::Failed(format!("HTTP {code}"))
                }
            }
            Err(_) => Delivery::Failed("Network error".into()),
        };
        let _ = sender.send(BgEvent::Sent { seq, delivery });
        if let Some(w) = waker {
            w();
        }
    });
}

fn disconnect(s: &mut State, tx: &mut Tx) {
    s.connect_attempt = s.connect_attempt.wrapping_add(1);
    s.connecting = false;
    s.screen = Screen::Connect;
    s.webhook = None;
    s.messages.clear();
    s.error = None;
    s.message_input.replace_text("");
    tx.focus("webhook-url", true);
    tx.announce("Disconnected", LiveRegion::Polite);
}

fn poll(s: &mut State, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(ev) = s.rx_bg.try_recv() {
        changed = true;
        match ev {
            BgEvent::Connected { attempt, result } => {
                if attempt != s.connect_attempt {
                    continue;
                }
                s.connecting = false;
                match result {
                    Ok(info) => {
                        let id = info.id.clone();
                        s.webhook = Some(info);
                        s.screen = Screen::Connected;
                        s.error = None;
                        s.messages.clear();
                        tx.focus("message-input", true);
                        tx.announce(format!("Connected to webhook {id}"), LiveRegion::Polite);
                    }
                    Err(msg) => {
                        s.error = Some(msg.clone());
                        tx.announce(msg, LiveRegion::Assertive);
                    }
                }
            }
            BgEvent::Sent { seq, delivery } => {
                if let Some(entry) = s.messages.iter_mut().find(|m| m.seq == seq) {
                    let announcement = match &delivery {
                        Delivery::Sent(_) => "Message sent",
                        Delivery::Failed(_) => "Message failed to send",
                        Delivery::Sending => "",
                    };
                    entry.delivery = delivery;
                    if !announcement.is_empty() {
                        tx.announce(announcement, LiveRegion::Polite);
                    }
                }
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// Vector icons (crisp on every OS and headless renderer)
// ---------------------------------------------------------------------------

fn icon_webhook(color: Color) -> El {
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M18 16.98h-5.99c-1.1 0-1.95.94-2.48 1.9A4 4 0 0 1 2 17c.01-.7.2-1.4.57-2",
            2.0,
            rune::LineCap::Round,
            color,
        )
        .stroke_svg(
            "M6 17l3.13-5.78c.53-.97.1-2.18-.5-3.1a4 4 0 1 1 6.89-4.06",
            2.0,
            rune::LineCap::Round,
            color,
        )
        .stroke_svg(
            "M12 6l3.13 5.73C15.66 12.7 16.9 13 18 13a4 4 0 0 1 0 8",
            2.0,
            rune::LineCap::Round,
            color,
        );
    canvas(shape).size(18.0, 18.0)
}

fn icon_sun(color: Color) -> El {
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41",
            1.9,
            rune::LineCap::Round,
            color,
        );
    canvas(shape).size(15.0, 15.0)
}

fn icon_moon(color: Color) -> El {
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z",
            1.9,
            rune::LineCap::Round,
            color,
        );
    canvas(shape).size(15.0, 15.0)
}

fn icon_eye(color: Color, slashed: bool) -> El {
    let mut shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z",
            1.8,
            rune::LineCap::Round,
            color,
        )
        .stroke_svg(
            "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
            1.8,
            rune::LineCap::Round,
            color,
        );
    if slashed {
        shape = shape.stroke_svg("M3 3l18 18", 1.8, rune::LineCap::Round, color);
    }
    canvas(shape).size(16.0, 16.0)
}

fn icon_send(color: Color) -> El {
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg("M22 2L11 13", 2.0, rune::LineCap::Round, color)
        .stroke_svg(
            "M22 2L15 22L11 13L2 9L22 2Z",
            2.0,
            rune::LineCap::Round,
            color,
        );
    canvas(shape).size(15.0, 15.0)
}

fn icon_alert(color: Color) -> El {
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 8v5M12 16.5v.01",
            2.0,
            rune::LineCap::Round,
            color,
        );
    canvas(shape).size(15.0, 15.0)
}

// ---------------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------------

fn header(s: &State, p: Palette) -> El {
    let badge = el()
        .size(34.0, 34.0)
        .radius(10.0)
        .fill(p.accent)
        .shadow(2.0, 10.0, p.accent.alpha(0.32))
        .center()
        .child(icon_webhook(p.accent_text));

    let brand = row()
        .gap(11.0)
        .center_y()
        .child(badge)
        .child(
            col()
                .gap(1.0)
                .child(
                    text("webhooktool")
                        .font(TextStyle::new(15.0, 650.0).tracking(-0.2))
                        .color(p.text),
                )
                .child(
                    text("by mace")
                        .font(TextStyle::new(11.5, 500.0))
                        .color(p.text_dim),
                ),
        );

    let theme_btn = el()
        .key("theme-toggle")
        .role("button")
        .label(if s.dark {
            "Switch to light theme"
        } else {
            "Switch to dark theme"
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(32.0, 32.0)
        .radius(radius::MD)
        .fill(p.surface)
        .border(1.0, p.border)
        .hover_fill(p.hover)
        .press_fill(p.press)
        .center()
        .on_press(|s: &mut State| s.dark = !s.dark)
        .child(if s.dark {
            icon_sun(p.text_muted)
        } else {
            icon_moon(p.text_muted)
        });

    let mut actions = row().gap(8.0).center_y();
    if s.screen == Screen::Connected {
        let disconnect_btn = el()
            .key("disconnect")
            .role("button")
            .label("Disconnect")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .h(32.0)
            .px(12.0)
            .radius(radius::MD)
            .fill(p.surface)
            .border(1.0, p.border)
            .hover_fill(p.hover)
            .press_fill(p.press)
            .center()
            .on_press(|s: &mut State, tx: &mut Tx| disconnect(s, tx))
            .child(
                text("Disconnect")
                    .font(TextStyle::new(12.5, 550.0))
                    .color(p.text_muted),
            );
        actions = actions.child(disconnect_btn);
    }
    actions = actions.child(theme_btn);

    row()
        .w_full()
        .justify_between()
        .center_y()
        .child(brand)
        .child(actions)
}

fn connect_view(s: &State, p: Palette) -> El {
    let field_inner = text_input(&s.url_input, TextStyle::new(13.5, 400.0).mono())
        .key("webhook-url")
        .label("Discord webhook URL")
        .placeholder("https://discord.com/api/webhooks/...", p.text_dim)
        .color(p.text)
        .grow(1.0)
        .shrink()
        .h(24.0)
        .on_edit(|s: &mut State| &mut s.url_input)
        .on_submit(|s: &mut State, tx: &mut Tx| connect_webhook(s, tx));

    let field_inner = if s.reveal_url {
        field_inner
    } else {
        field_inner.secure()
    };

    let eye_btn = el()
        .key("toggle-reveal")
        .role("button")
        .label(if s.reveal_url {
            "Hide webhook URL"
        } else {
            "Show webhook URL"
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(28.0, 28.0)
        .radius(radius::SM)
        .hover_fill(p.hover)
        .press_fill(p.press)
        .center()
        .on_press(|s: &mut State| s.reveal_url = !s.reveal_url)
        .child(icon_eye(p.text_muted, s.reveal_url));

    let input_box = row()
        .w_full()
        .h(46.0)
        .pl(14.0)
        .pr(9.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(p.input_bg)
        .border(1.0, if s.error.is_some() { p.danger.alpha(0.75) } else { p.border_strong })
        .child(field_inner)
        .child(eye_btn);

    let connect_label = if s.connecting {
        "Connecting..."
    } else {
        "Connect"
    };
    let connect_btn = el()
        .key("connect")
        .role("button")
        .label(connect_label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(44.0)
        .radius(10.0)
        .fill(if s.connecting { p.accent.alpha(0.65) } else { p.accent })
        .hover_fill(p.accent_hover)
        .press_fill(p.accent_press)
        .shadow(2.0, 10.0, p.accent.alpha(0.28))
        .center()
        .on_press(|s: &mut State, tx: &mut Tx| {
            if !s.connecting {
                connect_webhook(s, tx);
            }
        })
        .child(
            text(connect_label)
                .font(TextStyle::new(13.5, 600.0))
                .color(p.accent_text),
        );

    let mut card = col()
        .key("connect-card")
        .w_full()
        .padding(24.0)
        .gap(16.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .shadow(2.0, 6.0, p.shadow_soft)
        .shadow(14.0, 36.0, p.shadow)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    text("Connect a webhook")
                        .font(TextStyle::new(20.0, 650.0).tracking(-0.35))
                        .color(p.text),
                )
                .child(
                    text("Enter your Discord webhook URL to start sending messages. Input is masked by default.")
                        .font(TextStyle::new(13.0, 400.0).lh(19.0))
                        .color(p.text_muted)
                        .w_full()
                        .wrap(),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(7.0)
                .child(
                    text("WEBHOOK URL")
                        .font(TextStyle::new(10.5, 650.0).tracking(0.6))
                        .color(p.text_dim),
                )
                .child(input_box),
        );

    if let Some(err) = &s.error {
        card = card.child(
            row()
                .key("error-banner")
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .radius(9.0)
                .fill(p.danger_soft)
                .border(1.0, p.danger.alpha(0.32))
                .child(icon_alert(p.danger))
                .child(
                    text(err.clone())
                        .font(TextStyle::new(12.5, 500.0))
                        .color(p.danger)
                        .grow(1.0)
                        .shrink()
                        .wrap(),
                ),
        );
    }

    card = card.child(connect_btn);

    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(16.0)
        .child(card)
        .child(
            text("Only https://discord.com/api/webhooks/ URLs are accepted")
                .font(TextStyle::new(11.5, 450.0))
                .color(p.text_dim),
        )
}

fn message_row(entry: &MessageEntry, p: Palette) -> El {
    let (badge_text, badge_color) = match &entry.delivery {
        Delivery::Sending => ("Sending...".to_string(), p.warning),
        Delivery::Sent(code) => (format!("Sent · {code}"), p.success),
        Delivery::Failed(err) => (err.clone(), p.danger),
    };

    col()
        .key(format!("msg-{}", entry.seq))
        .w_full()
        .px(14.0)
        .py(11.0)
        .gap(6.0)
        .radius(12.0)
        .fill(p.bubble_out)
        .border(1.0, p.border)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(entry.username.clone())
                        .font(TextStyle::new(11.5, 600.0))
                        .color(p.text_muted),
                )
                .child(
                    text(badge_text)
                        .font(TextStyle::new(11.0, 550.0))
                        .color(badge_color),
                ),
        )
        .child(
            text(entry.content.clone())
                .font(TextStyle::new(13.5, 420.0).lh(19.0))
                .color(p.text)
                .w_full()
                .wrap(),
        )
}

fn connected_view(s: &State, p: Palette) -> El {
    let info = s.webhook.as_ref();
    let wh_name = info.map(|w| w.name.as_str()).unwrap_or("Webhook");
    let wh_id = info.map(|w| w.id.as_str()).unwrap_or("—");

    let status_card = row()
        .key("status-card")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(12.0)
        .center_y()
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .shadow(1.0, 4.0, p.shadow_soft)
        .child(
            el().size(36.0, 36.0)
                .radius(10.0)
                .fill(p.success_soft)
                .border(1.0, p.success.alpha(0.3))
                .center()
                .child(el().size(9.0, 9.0).radius(4.5).fill(p.success)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(3.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(wh_name.to_owned())
                                .font(TextStyle::new(14.5, 650.0).tracking(-0.15))
                                .color(p.text)
                                .truncate(),
                        )
                        .child(
                            el().px(7.0)
                                .py(2.0)
                                .radius(6.0)
                                .fill(p.success_soft)
                                .child(
                                    text("connected")
                                        .font(TextStyle::new(10.5, 600.0))
                                        .color(p.success),
                                ),
                        ),
                )
                .child(
                    text(format!("Webhook ID: {wh_id}"))
                        .font(TextStyle::new(11.5, 450.0).mono())
                        .color(p.text_muted)
                        .truncate(),
                ),
        );

    let sender_note = row()
        .w_full()
        .px(4.0)
        .justify_between()
        .center_y()
        .child(
            text("MESSAGE LOG")
                .font(TextStyle::new(10.5, 650.0).tracking(0.6))
                .color(p.text_dim),
        )
        .child(
            text(format!("as \"{wh_name} | webhooktool\""))
                .font(TextStyle::new(11.0, 450.0).mono())
                .color(p.text_dim),
        );

    let log_card = col()
        .key("log-card")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(14.0)
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .shadow(1.0, 4.0, p.shadow_soft);

    let log_card = if s.messages.is_empty() {
        log_card.child(
            col()
                .w_full()
                .grow(1.0)
                .center()
                .gap(6.0)
                .child(
                    text("No messages sent yet")
                        .font(TextStyle::new(13.5, 550.0))
                        .color(p.text_muted),
                )
                .child(
                    text("Type a message below and press Enter or Send.")
                        .font(TextStyle::new(12.0, 400.0))
                        .color(p.text_dim),
                ),
        )
    } else {
        let mut feed = col().key("message-list").w_full().gap(8.0);
        for entry in &s.messages {
            feed = feed.child(message_row(entry, p));
        }
        log_card.child(
            feed.scroll(ScrollSpec::stick_bottom())
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0),
        )
    };

    let char_count = s.message_input.text.chars().count();
    let count_color = if char_count > DISCORD_MAX_CHARS {
        p.danger
    } else if char_count > 1800 {
        p.warning
    } else {
        p.text_dim
    };

    let msg_field = text_input(&s.message_input, TextStyle::new(13.5, 400.0))
        .key("message-input")
        .label("Message content")
        .placeholder("send: write a message...", p.text_dim)
        .color(p.text)
        .grow(1.0)
        .shrink()
        .h(24.0)
        .on_edit(|s: &mut State| &mut s.message_input)
        .on_submit(|s: &mut State, tx: &mut Tx| send_message(s, tx));

    let can_send = !s.message_input.text.trim_end_matches(['\r', '\n']).is_empty();
    let send_btn = row()
        .key("send-btn")
        .role("button")
        .label("Send message")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(38.0)
        .px(16.0)
        .gap(7.0)
        .radius(9.0)
        .fill(if can_send { p.accent } else { p.surface_alt })
        .hover_fill(if can_send { p.accent_hover } else { p.hover })
        .press_fill(if can_send { p.accent_press } else { p.press })
        .center()
        .on_press(|s: &mut State, tx: &mut Tx| send_message(s, tx))
        .child(icon_send(if can_send { p.accent_text } else { p.text_dim }))
        .child(
            text("Send")
                .font(TextStyle::new(13.0, 600.0))
                .color(if can_send { p.accent_text } else { p.text_dim }),
        );

    let composer = col()
        .key("composer")
        .w_full()
        .pl(14.0)
        .pr(9.0)
        .py(9.0)
        .gap(6.0)
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border_strong)
        .shadow(2.0, 10.0, p.shadow_soft)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(msg_field)
                .child(send_btn),
        )
        .child(
            row()
                .w_full()
                .px(2.0)
                .justify_between()
                .child(
                    text("Enter to send · Disconnect to switch webhooks")
                        .font(TextStyle::new(10.5, 450.0))
                        .color(p.text_dim),
                )
                .child(
                    text(format!("{char_count}/{DISCORD_MAX_CHARS}"))
                        .font(TextStyle::new(10.5, 500.0).mono())
                        .color(count_color),
                ),
        );

    col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .gap(12.0)
        .child(status_card)
        .child(sender_note)
        .child(log_card)
        .child(composer)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let p = palette(s.dark);
    let body = match s.screen {
        Screen::Connect => connect_view(s, p),
        Screen::Connected => connected_view(s, p),
    };
    col()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(16.0)
        .fill(p.bg)
        .child(header(s, p))
        .child(body)
}

// ---------------------------------------------------------------------------
// Headless scenes & entry point
// ---------------------------------------------------------------------------

fn sample_webhook() -> WebhookInfo {
    WebhookInfo {
        id: "1234567890123456789".into(),
        name: "Deploy Bot".into(),
        url: "https://discord.com/api/webhooks/1234567890123456789/token".into(),
    }
}

fn setup_connected(s: &mut State) {
    s.screen = Screen::Connected;
    s.webhook = Some(sample_webhook());
}

fn setup_chat(s: &mut State) {
    setup_connected(s);
    s.messages = vec![
        MessageEntry {
            seq: 1,
            content: "Build #412 succeeded — deploying to staging now.".into(),
            username: "Deploy Bot | webhooktool".into(),
            delivery: Delivery::Sent(204),
        },
        MessageEntry {
            seq: 2,
            content: "Smoke tests passed across all endpoints.".into(),
            username: "Deploy Bot | webhooktool".into(),
            delivery: Delivery::Sent(204),
        },
        MessageEntry {
            seq: 3,
            content: "Heads up: retrying canary webhook notification.".into(),
            username: "Deploy Bot | webhooktool".into(),
            delivery: Delivery::Failed("HTTP 429".into()),
        },
    ];
    s.next_seq = 4;
    s.message_input.replace_text("Production rollout complete!");
}

fn main() {
    let mut spec = AppSpec::new("webhooktool", (540.0, 620.0), State::default, view);
    spec.setup = Some(|s: &mut State, waker| {
        s.waker = Some(waker);
    });
    spec.poll = Some(poll);
    spec.scenes = &[
        ("default", |_| {}),
        ("error-url", |s| {
            s.url_input.replace_text("https://example.com/not-a-webhook");
            s.error = Some("not a discord webhook try again".into());
        }),
        ("error-connect", |s| {
            s.url_input
                .replace_text("https://discord.com/api/webhooks/000/bad");
            s.error = Some("cant connect try again (check your webhook link)".into());
        }),
        ("connected", setup_connected),
        ("chat", setup_chat),
        ("light", |s| {
            setup_chat(s);
            s.dark = false;
        }),
        ("light-connect", |s| {
            s.dark = false;
        }),
    ];
    rune::run(spec);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn invalid_webhook_url_shows_error() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State::default(), view, (540.0, 620.0), env);
        rt.frame(0.0);
        rt.update(|s, tx| {
            s.url_input.replace_text("not-a-webhook");
            connect_webhook(s, tx);
        });
        rt.frame(0.0);
        assert_eq!(
            rt.state.error.as_deref(),
            Some("not a discord webhook try again")
        );
        assert!(rt.find("error-banner").is_some());
    }

    #[test]
    fn theme_toggle_and_disconnect_work() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State::default(), view, (540.0, 620.0), env);
        rt.update(|s, _| setup_chat(s));
        rt.frame(0.0);
        assert!(rt.state.dark);
        assert!(rt.find("status-card").is_some());

        let (x, y) = rt.find("theme-toggle").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(!rt.state.dark);

        let (dx, dy) = rt.find("disconnect").unwrap();
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(0.0);
        assert!(matches!(rt.state.screen, Screen::Connect));
        assert!(rt.state.webhook.is_none());
        assert!(rt.state.messages.is_empty());
        assert!(rt.find("connect-card").is_some());
    }
}
