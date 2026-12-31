//! Starts the real app without a driver, as a double click does, and looks at it from outside:
//! whether it still runs, and which network sockets it holds. Works on Linux, macOS and Windows.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Output};

use crate::wait_until;
#[cfg(target_os = "linux")]
use crate::window::{Process, live_on, start_screen};

/// What the names of the web view's processes have in common. On Linux and macOS it is WebKit, on
/// Windows WebView2.
const WEB_VIEW: &str = if cfg!(windows) {
    "msedgewebview2"
} else {
    "WebKit"
};

/// The app, running in a window of its own. Dropping it ends it.
pub struct App {
    child: Child,
    /// Web views that ran before the app did, so they belong to other programs.
    others: BTreeSet<u32>,
    #[cfg(target_os = "linux")]
    _screen: Process,
}

/// A network socket that is open, and the program that holds it.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Connection {
    pub process: String,
    /// What `lsof` or `netstat` says about it.
    pub socket: String,
}

impl App {
    /// Starts `app` and waits until its web view runs. On Linux, `home` is its home folder. On
    /// Windows, it is only where WebView2 keeps its files. macOS has no such setting.
    pub fn start(app: &Path, home: &Path) -> Self {
        fs::create_dir_all(home).expect("create the app's home folder");
        let web_views = processes().into_iter().filter(Running::is_web_view);
        let others = web_views.map(|p| p.id).collect();

        let mut command = Command::new(app);
        // Apps that share this folder also share WebView2's processes.
        command.env("WEBVIEW2_USER_DATA_FOLDER", home);
        #[cfg(target_os = "linux")]
        let screen = {
            let (screen, display) = start_screen();
            live_on(&mut command, &display, home);
            screen
        };
        let child = command
            .spawn()
            .unwrap_or_else(|e| panic!("{} did not start: {e}", app.display()));
        let mut app = Self {
            child,
            others,
            #[cfg(target_os = "linux")]
            _screen: screen,
        };
        wait_until("the app's web view", || {
            app.assert_open();
            app.processes()
                .iter()
                .any(Running::is_web_view)
                .then_some(())
        });
        app
    }

    /// Fails if the app has ended.
    pub fn assert_open(&mut self) {
        let ended = self.child.try_wait().expect("ask how the app is doing");
        assert!(ended.is_none(), "the app ended by itself: {ended:?}");
    }

    /// Every network socket that the app and its web view hold right now, listening ones included.
    pub fn connections(&self) -> Vec<Connection> {
        let ours = self.processes();
        let holder = |id: u32| ours.iter().find(|p| p.id == id);
        sockets()
            .into_iter()
            .filter_map(|(id, socket)| {
                let process = holder(id)?.name.clone();
                Some(Connection { process, socket })
            })
            .collect()
    }

    /// The app, all that it started, and its web view, which macOS starts on the app's behalf.
    fn processes(&self) -> Vec<Running> {
        let (mut ours, mut rest): (Vec<_>, Vec<_>) = processes().into_iter().partition(|p| {
            p.id == self.child.id() || (p.is_web_view() && !self.others.contains(&p.id))
        });
        loop {
            let (children, others): (Vec<_>, Vec<_>) = rest
                .into_iter()
                .partition(|p| ours.iter().any(|parent| parent.id == p.parent));
            if children.is_empty() {
                return ours;
            }
            ours.extend(children);
            rest = others;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // The web view's processes end once the app is gone.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A running program.
struct Running {
    id: u32,
    parent: u32,
    name: String,
}

impl Running {
    /// Reads `id parent name`. macOS gives the full path as the name.
    fn read(line: &str) -> Option<Self> {
        let (id, rest) = line.trim().split_once(char::is_whitespace)?;
        let (parent, name) = rest.trim().split_once(char::is_whitespace)?;
        Some(Self {
            id: id.parse().ok()?,
            parent: parent.parse().ok()?,
            name: name.trim().rsplit('/').next()?.to_owned(),
        })
    }

    fn is_web_view(&self) -> bool {
        self.name.contains(WEB_VIEW)
    }
}

/// Every program on this computer.
fn processes() -> Vec<Running> {
    let output = if cfg!(windows) {
        run(Command::new("powershell").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance Win32_Process | \
             ForEach-Object { '{0} {1} {2}' -f $_.ProcessId, $_.ParentProcessId, $_.Name }",
        ]))
    } else {
        run(Command::new("ps").args(["-A", "-o", "pid=,ppid=,comm="]))
    };
    assert!(output.status.success(), "no list of programs: {output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().filter_map(Running::read).collect()
}

/// Every network socket that this user can see, with the ID of the program that holds it.
fn sockets() -> Vec<(u32, String)> {
    // Without names for addresses and ports: looking those up would open sockets as well.
    // `lsof` also ends with an error when it finds nothing, so its status says little. The test
    // below shows that it works.
    let output = if cfg!(windows) {
        run(Command::new("netstat").arg("-ano"))
    } else {
        run(Command::new("lsof").args(["-nP", "-i"]))
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .filter_map(|line| {
            let columns: Vec<_> = line.split_whitespace().collect();
            let id = if cfg!(windows) {
                columns.last()
            } else {
                columns.get(1)
            };
            Some((id?.parse().ok()?, columns.join(" ")))
        })
        .collect()
}

fn run(command: &mut Command) -> Output {
    let name = command.get_program().to_string_lossy().into_owned();
    command
        .output()
        .unwrap_or_else(|e| panic!("{name} did not start, is it installed? {e}"))
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
    use std::process;

    use super::{processes, sockets};

    #[test]
    fn open_sockets_are_listed_with_the_program_that_holds_them() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let server = listener.local_addr().expect("its address");
        let client = TcpStream::connect(server).expect("a connection");
        let client = client.local_addr().expect("its address");
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
        let udp = udp.local_addr().expect("its address");

        let listed = sockets();

        for address in [server, client, udp] {
            assert!(
                listed.iter().any(|(id, line)| *id == process::id()
                    && line
                        .split([' ', '-', '>'])
                        .any(|w| w == address.to_string())),
                "{address} is not in {listed:#?}"
            );
        }
    }

    #[test]
    fn a_running_program_is_listed_with_its_parent() {
        let me = processes()
            .into_iter()
            .find(|p| p.id == process::id())
            .expect("this test program");

        assert!(me.name.starts_with("harness"), "{}", me.name);
        assert!(processes().iter().any(|p| p.id == me.parent));
    }
}
