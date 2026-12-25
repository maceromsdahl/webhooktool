use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use serde_json::{json, Value};
use std::io::{self, IsTerminal, Write};
use std::process::{self, Command};
use std::thread;
use std::time::Duration;
use ureq::Agent;

const BANNER: &str = r#"
██     ██ ███████ ██████  ██   ██  ██████   ██████  ██   ██     ████████  ██████   ██████  ██      
██     ██ ██      ██   ██ ██   ██ ██    ██ ██    ██ ██  ██         ██    ██    ██ ██    ██ ██      
██  █  ██ █████   ██████  ███████ ██    ██ ██    ██ █████          ██    ██    ██ ██    ██ ██      
██ ███ ██ ██      ██   ██ ██   ██ ██    ██ ██    ██ ██  ██         ██    ██    ██ ██    ██ ██      
 ███ ███  ███████ ██████  ██   ██  ██████   ██████  ██   ██        ██     ██████   ██████  ███████ by mace 
                                                                                                       
                                                                                                       
          "#;

fn cls() {
    #[cfg(windows)]
    let _ = Command::new("cmd").args(["/c", "cls"]).status();
    #[cfg(not(windows))]
    let _ = Command::new("clear").status();
}

fn exit_clean() -> ! {
    cls();
    process::exit(0);
}

fn reset() {
    cls();
    println!("{BANNER}");
}

struct RawModeGuard;

impl RawModeGuard {
    fn new() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

fn trim_newline(s: &mut String) {
    while s.ends_with('\n') || s.ends_with('\r') {
        s.pop();
    }
}

fn read_hidden_input(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();

    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        match io::stdin().read_line(&mut buf) {
            Ok(0) | Err(_) => exit_clean(),
            Ok(_) => {
                trim_newline(&mut buf);
                return buf;
            }
        }
    }

    let Ok(_guard) = RawModeGuard::new() else {
        let mut buf = String::new();
        match io::stdin().read_line(&mut buf) {
            Ok(0) | Err(_) => exit_clean(),
            Ok(_) => {
                trim_newline(&mut buf);
                return buf;
            }
        }
    };

    let mut buf = String::new();
    loop {
        match event::read() {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
                match key.code {
                    KeyCode::Char('c') if ctrl => {
                        drop(_guard);
                        exit_clean();
                    }
                    KeyCode::Char('d') if ctrl && buf.is_empty() => {
                        drop(_guard);
                        exit_clean();
                    }
                    KeyCode::Char('u') if ctrl => {
                        buf.clear();
                    }
                    KeyCode::Enter => {
                        print!("\r\n");
                        let _ = io::stdout().flush();
                        return buf;
                    }
                    KeyCode::Backspace => {
                        buf.pop();
                    }
                    KeyCode::Char(c)
                        if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) =>
                    {
                        buf.push(c);
                    }
                    _ => {}
                }
            }
            Ok(Event::Paste(text)) => {
                let line = text.lines().next().unwrap_or("");
                buf.push_str(line);
            }
            Err(_) => {
                drop(_guard);
                exit_clean();
            }
            _ => {}
        }
    }
}

fn read_input(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();

    let mut buf = String::new();
    match io::stdin().read_line(&mut buf) {
        Ok(0) | Err(_) => exit_clean(),
        Ok(_) => {
            trim_newline(&mut buf);
            buf
        }
    }
}

fn send(agent: &Agent, url: &str, webhook_info: &Value) -> Result<(), ()> {
    reset();
    println!("connected (use ctrl+c to exit)");
    let id = webhook_info.get("id").and_then(Value::as_str).ok_or(())?;
    println!("Webhook ID: {id}");
    let x = read_input("send: ");
    let name = webhook_info.get("name").and_then(Value::as_str).ok_or(())?;
    let data = json!({
        "content": x,
        "username": format!("{name} | webhooktool"),
    });
    let _ = agent.post(url).send_json(&data);
    Ok(())
}

fn show_error_and_exit(msg: &str) -> ! {
    println!("{msg}");
    thread::sleep(Duration::from_secs(3));
    exit_clean();
}

fn main() {
    let _ = ctrlc::set_handler(|| {
        exit_clean();
    });

    reset();
    let url = read_hidden_input("webhook: ");

    if url.contains("https://discord.com/api/webhooks/") {
        let config = ureq::config::Config::builder()
            .http_status_as_error(false)
            .build();
        let agent = Agent::new_with_config(config);

        let body = match agent
            .get(&url)
            .call()
            .and_then(|mut r| r.body_mut().read_to_string())
        {
            Ok(b) => b,
            Err(_) => show_error_and_exit("cant connect try again (check your webhook link)"),
        };

        let y: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(_) => show_error_and_exit("cant connect try again (check your webhook link)"),
        };

        let Some(id) = y.get("id") else {
            show_error_and_exit("cant connect try again (check your webhook link)");
        };

        while id != &json!(0) {
            if send(&agent, &url, &y).is_err() {
                show_error_and_exit("cant connect try again (check your webhook link)");
            }
        }
    } else {
        show_error_and_exit("not a discord webhook try again");
    }
}
