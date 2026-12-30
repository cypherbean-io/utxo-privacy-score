//! Opens the real app on Linux and drives its window, the way a person would.
//!
//! Each window gets its own hidden screen (Xvfb) and its own home folder, so a test neither
//! disturbs nor depends on the desktop it runs on. A missing tool fails the test. It never skips.
#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How long a window, an element or a text may take to appear.
const PATIENCE: Duration = Duration::from_secs(20);

/// The key under which WebDriver returns an element: <https://www.w3.org/TR/webdriver2/#elements>
const ELEMENT: &str = "element-6066-11e4-a52e-4f735466cecf";

/// The app, running in a window on a hidden screen. Dropping it closes everything it started.
pub struct Window {
    session: String,
    port: u16,
    // Dropped in this order: the driver first, then the screen it draws on.
    _driver: Process,
    _screen: Process,
}

impl Window {
    /// Starts `app` with `home` as its home folder and waits until its page has loaded.
    pub fn open(app: &Path, home: &Path) -> Self {
        fs::create_dir_all(home).expect("create the app's home folder");
        let (screen, display) = start_screen();
        let (driver, port) = start_driver(&display, home);

        let options = json!({ "tauri:options": { "application": app } });
        let answer = request(
            port,
            "POST",
            "/session",
            &json!({ "capabilities": { "alwaysMatch": options } }),
        );
        let id = answer["sessionId"].as_str().expect("a session ID");
        let window = Self {
            session: format!("/session/{id}"),
            port,
            _driver: driver,
            _screen: screen,
        };

        let loaded = json!({
            "script": "return location.href !== 'about:blank' && document.readyState === 'complete'",
            "args": [],
        });
        wait_until("the page to load", || {
            (window.post("/execute/sync", &loaded) == true).then_some(())
        });
        window
    }

    /// Types `text` into the element that the CSS selector `css` finds.
    pub fn type_into(&self, css: &str, text: &str) {
        let element = self.find(css);
        self.post(&format!("{element}/value"), &json!({ "text": text }));
    }

    /// Clicks the element that `css` finds.
    pub fn click(&self, css: &str) {
        let element = self.find(css);
        self.post(&format!("{element}/click"), &json!({}));
    }

    /// Waits until the element that `css` finds shows some text, and returns it.
    pub fn wait_for_text(&self, css: &str) -> String {
        let path = format!("{}{}/text", self.session, self.find(css));
        wait_until(&format!("a text in {css}"), || {
            let answer = request(self.port, "GET", &path, &Value::Null);
            let text = answer.as_str().expect("a text").to_owned();
            (!text.is_empty()).then_some(text)
        })
    }

    fn find(&self, css: &str) -> String {
        let element = self.post(
            "/element",
            &json!({ "using": "css selector", "value": css }),
        );
        format!("/element/{}", element[ELEMENT].as_str().expect("an ID"))
    }

    fn post(&self, path: &str, body: &Value) -> Value {
        request(self.port, "POST", &format!("{}{path}", self.session), body)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // Closes the app. If it can't, dropping the driver ends the app with it.
        let _ = try_request(self.port, "DELETE", &self.session, &Value::Null);
    }
}

/// A program and everything it starts in turn. Dropping it ends them all.
struct Process(Child);

impl Process {
    fn start(command: &mut Command) -> Self {
        let name = command.get_program().to_string_lossy().into_owned();
        let child = command
            .process_group(0)
            .spawn()
            .unwrap_or_else(|e| panic!("{name} did not start, is it installed? {e}"));
        Self(child)
    }

    fn signal(&self, signal: &str) {
        let group = format!("-{}", self.0.id());
        let _ = Command::new("kill")
            .args([signal, "--", &group])
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.signal("-TERM");
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(self.0.try_wait(), Ok(None)) && Instant::now() < deadline {
            sleep(Duration::from_millis(20));
        }
        self.signal("-KILL"); // whatever is left of the group
        let _ = self.0.wait();
    }
}

/// Starts a hidden screen and returns the name programs reach it by, such as `:1`.
fn start_screen() -> (Process, String) {
    let mut screen = Process::start(
        Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1280x800x24"])
            .args(["-nolisten", "tcp"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    );
    // Xvfb picks a free number and writes it once it is ready.
    let mut number = String::new();
    let stdout = screen.0.stdout.take().expect("Xvfb's output");
    BufReader::new(stdout)
        .read_line(&mut number)
        .expect("read Xvfb's display number");
    assert!(!number.trim().is_empty(), "Xvfb ended before it was ready");
    (screen, format!(":{}", number.trim()))
}

/// Starts `tauri-driver`, which opens the app and passes commands on to its web view.
fn start_driver(display: &str, home: &Path) -> (Process, u16) {
    let (port, native_port) = free_ports();
    let mut driver = Process::start(
        Command::new("tauri-driver")
            .args(["--port", &port.to_string()])
            .args(["--native-port", &native_port.to_string()])
            .env("DISPLAY", display)
            .env("GDK_BACKEND", "x11")
            .env_remove("WAYLAND_DISPLAY")
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .stdout(Stdio::null()),
    );
    wait_until("tauri-driver to answer", || {
        if let Ok(Some(status)) = driver.0.try_wait() {
            panic!("tauri-driver ended early ({status}). Is WebKitWebDriver installed?");
        }
        try_request(port, "GET", "/status", &Value::Null).ok()
    });
    (driver, port)
}

/// Two ports that nothing listens on. Held together, so they can't be the same one.
fn free_ports() -> (u16, u16) {
    let listen = || TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    let (a, b) = (listen(), listen());
    let port = |l: &TcpListener| l.local_addr().expect("its address").port();
    (port(&a), port(&b))
}

fn wait_until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(Instant::now() < deadline, "gave up waiting for {what}");
        sleep(Duration::from_millis(50));
    }
}

fn request(port: u16, method: &str, path: &str, body: &Value) -> Value {
    try_request(port, method, path, body).unwrap_or_else(|e| panic!("{method} {path}: {e}"))
}

/// One WebDriver command: an HTTP request with a JSON body, answered by `{"value": ...}`.
fn try_request(port: u16, method: &str, path: &str, body: &Value) -> Result<Value, String> {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let mut answer = String::new();
    let mut exchange = || {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(PATIENCE))?;
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        stream.read_to_string(&mut answer)
    };
    exchange().map_err(|e: std::io::Error| e.to_string())?;

    let (head, body) = answer.split_once("\r\n\r\n").ok_or("an answer cut short")?;
    let mut json: Value = serde_json::from_str(body).map_err(|e| format!("{e} in {body:?}"))?;
    let value = json["value"].take();
    if head.starts_with("HTTP/1.1 200 ") {
        Ok(value)
    } else {
        Err(value.to_string())
    }
}
