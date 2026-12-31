# Spec: UTXO privacy score

A desktop app for macOS, Linux and Windows. You paste one Bitcoin coin. The app asks the
Electrum server on your own node about it, and shows a score out of 100 for how hard that coin
is to link, on the blockchain, to your other coins. It says why, and what to avoid.

| Word | Meaning in this spec |
| --- | --- |
| Coin | one unspent output, written `txid:vout` |
| Address | the locking script of an output |
| Creating transaction | the transaction that made the coin |
| Funding coin, funding address | a coin that the creating transaction spent, and its address |
| Spendable output | any output except `OP_RETURN` |
| Your server | the Electrum server (Fulcrum or electrs) on your Bitcoin node |

## 1. Problem

People who run their own node can't easily see what a coin gives away before they spend it.

- Websites and public Electrum servers can answer, but they learn which coin was asked about and
  from which internet address. That is what the person wanted to keep private.
- Bitcoin Core can only say whether an address was used before by rescanning the whole blockchain,
  or with an extra index of [about 12 GB](https://delvingbitcoin.org/t/reducing-bitcoin-full-node-storage-without-consensus-changes/2790).
- Reading the blockchain by hand means recognising change, merged addresses and CoinJoins across
  several transactions.

This app is for someone with a node and an Electrum server who wants that answer, explained,
without asking anyone else.

## 2. Scope

**In**

- One coin at a time, pasted as `txid:vout`.
- One Electrum server, yours, reached over TLS and recognised by its certificate file. It can be
  on this computer, on a private network or on Tailscale.
- A score out of 100, the findings that add up to it, an explanation of each, and what to avoid.
- Findings: how the coin came about (payment, change, moved, merged, CoinJoin, mined), address
  reuse, and leaks carried over from up to 5 steps back.
- "At most N" when a check could not finish.
- Mainnet, and testnet3, testnet4, signet and regtest, labelled as test networks.
- Installers for macOS, Linux and Windows on GitHub: unsigned, with proof of where they were built.

**Out**

- Bitcoin Core's own interface (RPC), and any server that needs a login.
- Servers without TLS. Put stunnel or a reverse proxy in front; direct support may come later.
- Host names and public internet addresses.
- Wallets: extended public keys, descriptors, lists of coins, labels (BIP-329), seeds, signing.
- Who knows your name: exchanges, shops, people who paid you.
- Simulating a spend, and recommending a wallet or service.
- Other analysis: transaction entropy, wallet fingerprints, timing, matching amounts across
  transactions, recognising PayJoin or Lightning, what later happened to the other outputs.
- History, export, logs, telemetry, crash reports, update checks.
- Paid code signing, app stores, automatic updates, AppImage, phones, languages besides English.

## 3. Design

Values marked \* were not settled in the interview. They were chosen while writing this spec.

### 3.1 Parts

| Part | Does |
| --- | --- |
| `crates/score` | the rules, the trace back, the words for each finding; no network, files or clock |
| `crates/electrum` | address rule, certificate, TLS, the seven calls, limits; no files |
| `app` | the Tauri window, the commands below, the settings file |
| `ui` | `index.html`, `style.css`, `main.js`; no npm |
| `tests/harness` | starts Bitcoin Core and Fulcrum, makes coins, drives the window |
| `nix/test-tools.nix`, `scripts/verify.sh` | pinned test tools; the Verification procedure |

`crates/score` asks for data through one trait, so its rules can be tested without a server:

```rust
pub trait Chain {
    fn transaction(&mut self, id: Txid) -> Result<Arc<Transaction>, LookupError>;
    fn history(&mut self, address: &Script) -> Result<Vec<HistoryEntry>, LookupError>;
    fn unspent(&mut self, address: &Script) -> Result<Vec<UnspentEntry>, LookupError>;
}

/// `Report`: score, findings with points, what could not be checked. `Refusal`: why no score.
pub fn check(coin: OutPoint, chain: &mut impl Chain, limits: &Limits) -> Result<Report, Refusal>;
```

The window can call five commands: `connect` (address, certificate text), `saved_server`,
`forget_server`, `check_coin` (the pasted text) and `cancel_check`. Rust builds every text the
window shows. Network code is blocking and runs on its own thread, one check at a time.

### 3.2 Connecting to your server

**Address.** `IP:port` only. Anything outside this table is refused before a connection is made,
and names are never looked up. IPv4 written as IPv6 (`::ffff:8.8.8.8`) is unwrapped first.

| Accepted | For |
| --- | --- |
| `127.0.0.0/8`, `::1`, and `localhost`, read as `127.0.0.1` | an SSH tunnel, or a node on this computer |
| `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` | a home network, WireGuard, Tailscale over IPv6 |
| `100.64.0.0/10` | Tailscale |

**Certificate.** You pick your server's certificate file (PEM, up to 64 kB; the first certificate
in it counts). The server must show exactly that certificate and prove it holds the private key.
Names, dates and issuers are ignored, so self-signed and expired certificates work. There is no
"trust it anyway": a new certificate means picking a new file. TLS session resumption is off, so
every connection proves it again.

- A file that contains a private key is refused, and nothing from it is kept.
- A version 1 certificate is refused, because the TLS library can't check its key. The app then
  shows the command that makes a new one:

```bash
openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 3650 -subj "/O=electrum" \
  -keyout key.pem -out cert.pem
```

**Calls.** [Electrum protocol](https://electrum-protocol.readthedocs.io/) 1.4, which Fulcrum and
electrs both speak. One connection per check, one request at a time. Only these seven calls:
`server.version`, `server.features`, `blockchain.headers.subscribe`, `blockchain.block.header`,
`blockchain.transaction.get`, `blockchain.scripthash.get_history` and
`blockchain.scripthash.listunspent`. The network is recognised by its genesis block.

**Doubting the answers.**

- The app recomputes the ID of every transaction. Inputs name transactions by ID, so a server
  can't invent a coin's past.
- A history must contain the transaction we already know touched that address. For an address over
  its history limit, Fulcrum sends an empty list and no error, so the most reused addresses look
  unused. The app treats that as heavy reuse.
- One answer may take 60 seconds and 32 MB. One check may use 500 lookups, at most 400 of them on
  the inputs of the creating transaction.\*

### 3.3 Scoring rules, version 1

Start at 100 and subtract. Points round up, the score never drops below 0, and every coin loses at
least 1, so nothing scores 100. The points are judgement calls, not measured probabilities. The
app shows "Scoring rules 1", so scores stay comparable if the rules change.

**A. How the coin came about.** Exactly one applies: the first that fits.

| Finding | Fits when | Points |
| --- | --- | --- |
| Mined | the creating transaction is a coinbase | 15\* |
| CoinJoin output | the coin is one of *n* equal outputs of a CoinJoin | 30 ÷ *n* |
| CoinJoin leftover | any other output of a CoinJoin | 40\* |
| Merged into one | the only spendable output, funded from 2 or more addresses | 40 |
| Moved whole | the only spendable output, funded from 1 address | 25\* |
| Recognisable change | it has more of the signs below than any other output | one sign 25, two 35\*, three or more 40 |
| Ordinary payment | anything else | 15 |

A transaction counts as a CoinJoin when at least 3 spendable outputs have the same amount, each at
a different address, and at least as many different addresses funded it. A business paying several
people the same amount can look identical, and the app can't tell them apart.

**Signs of change**, for transactions with 2 or more spendable outputs. Signs 2 to 5 count only
when they fit exactly one output. A tie makes the coin an ordinary payment.

1. *Returned to sender*: the output's address also funded the transaction. This decides it alone:
   that output costs 40, and the others are ordinary payments.
2. *Same type*: all funding addresses are of one type, and only this output is of that type.
3. *Round payment*: only this output is not a multiple of 10,000 sats.
4. *Smaller than any input*: there are 2 or more inputs, and only this output is smaller than each.
5. *New address*: only this output's address has no earlier transaction. Looked up only when it
   can change the result, and the lookups end at a second new address.

[Published work](https://arxiv.org/abs/2107.05749) finds signs like these rarely wrong, but they
miss much of the change. So "ordinary payment" means "nothing marks it as change", and the app
says so.

**B. What your earlier coins add.** Only for merged into one, moved whole and recognisable change,
where the funding coins had the same owner.

| Finding | Points |
| --- | --- |
| Merged addresses | 5 for each funding address after the first, at most 25 |
| Carried over | half the worst leak among the funding coins, at most 30\* |

An earlier coin's leak is its own address reuse, merged addresses and carried-over points, by the
same rules. How it came about adds nothing, but decides whether the trace goes on: it ends at
payments, mined coins and CoinJoins, and after 5 steps. So heavy reuse 1, 2, 3, 4 or 5 steps back
costs 30, 15, 8, 4 or 2. The trace takes the nearest coins first and stops once it reaches 30.

**C. Address reuse.** Always. Counts the transactions that touched the coin's address, apart from
the creating one. If the creating transaction paid the address twice, that counts as one more. For
an earlier coin, the transaction that spent it doesn't count.

| Other transactions | Points |
| --- | --- |
| none | 0 |
| only ones that left unspent coins of 1,000 sats or less, which anyone can send | 10\* |
| one | 50 |
| two or more | 60\* |
| unknown, because the history leaves out the creating transaction | 60\*, "probably reused heavily" |

**D. Notes, no points.** The coin is not confirmed yet. It holds 1,000 sats or less, and may have
been sent to track you. It is on a test network.

**Bands.**\* 80–99 Hard to link, 60–79 Partly linked, 30–59 Clearly linked, 0–29 Exposed.

**"At most N".** When something could not be checked, the cheapest outcome that is still possible
counts. So N is an upper limit: what is missing can only lower it. For example, a sign of change
that could not be checked counts for the other outputs, and a CoinJoin that can't be ruled out
counts as one. What is missing is named under the score. There is one exception: an address whose
history leaves out the creating transaction always counts as heavily used.

**What to avoid**, by finding:

| Finding | Advice |
| --- | --- |
| Ordinary payment, mined | Spending this coin together with coins from elsewhere ties them together. |
| CoinJoin output | Don't spend it with other coins, least of all the leftover: that undoes the mixing. |
| Change, moved whole, CoinJoin leftover | Keep it apart from coins you don't want tied to the earlier payment. |
| Merged addresses, carried over | Spend this coin on its own. Adding others ties them to those addresses too. |
| Address reuse | Don't give this address out again. |
| Tiny coins at the address | Don't spend those tiny coins. |

### 3.4 Examples

The nine approved in the interview, and one for the history limit. They are the main test data.
Every funding coin sits at its own address, used once, unless the example says otherwise.

| # | Coin | Score | Points |
| --- | --- | --- | --- |
| 1 | CoinJoin output, 1 of 50 equal | 99 | 1 |
| 2 | CoinJoin output, 1 of 5 equal | 94 | 6 |
| 3 | Payment to a new address | 85 | 15 |
| 4 | Change with one sign | 75 | 25 |
| 5 | Change with three signs (2, 3 and 5) | 60 | 40 |
| 6 | Change with three signs (2, 3 and 4), funded from 3 addresses | 50 | 40 + 10 |
| 7 | Payment to an address used once before | 35 | 15 + 50 |
| 8 | 10 addresses merged into one | 35 | 40 + 25 |
| 9 | Change back to its own address | 10 | 40 + 50 |
| 10 | Mined, at an address over the server's history limit | At most 25 | 15 + 60 |

### 3.5 When something goes wrong

| Situation | What you see |
| --- | --- |
| The text is not `txid:vout` | "Paste a coin as transaction ID, colon, output number." |
| The address is public, a name, or has no port | refused before connecting, with what is accepted |
| Nothing answers | "Nothing answers there. Is your tunnel running?" |
| macOS finds no way to the address, or blocked it | the same, and where to allow the app to use the local network |
| The port does not use TLS | says so |
| Another certificate, or no proof of its key | "This is not the server you picked the certificate for." The coin was not sent |
| Protocol 1.4 refused, or an unknown network | says which |
| Unknown transaction, no such output, `OP_RETURN`, or already spent | says which |
| A transaction does not match its ID | "Your server sent the wrong transaction." The check ends |
| The creating transaction or its funding transactions can't be read | no score, and why |
| A history or an earlier coin can't be read, the connection drops, the lookups run out, or there are over 400 inputs | "At most N", what is missing, and "Check again" |
| On mainnet, the server's newest block is over 3 hours old\* | "At most N": it may have missed recent payments, or this computer's clock is wrong |
| The settings file is damaged | opens on the Server screen and says so |

### 3.6 Window and settings file

Two screens. *Server*: address, certificate file, Connect, Forget. *Coin*: the approved layout.

```
Coin  3f1c...a902:1              [ Check ]
------------------------------------------
  50   Clearly linked
       0.04310522 BTC, 2 days old

 -40   Recognisable as change
       Same address type as the inputs, the
       other output is a round 0.01 BTC, and
       it is smaller than any input.
 -10   Ties 3 addresses together
       The payment that made this coin merged
       coins from 3 addresses.
   0   Address not reused

What to avoid
  Spend this coin on its own. Adding others
  ties them to those 3 addresses too.

Not covered: who knows your name.
```

- The page can't load anything from outside. Its content policy is `default-src 'none';
  script-src 'self'; style-src 'self'; connect-src ipc: http://ipc.localhost`. It refuses to open
  any other page, and has no links.
- Text is placed with `textContent`, never as HTML.
- Release builds have no developer tools. Autofill and spell checking are off for the coin box.
  Tauri's default browser arguments stay as they are: on Windows they switch SmartScreen off.
- The web view runs in private mode on macOS and Windows. On Linux that mode blocks automated
  tests, so a test searches the app's folders for the coin instead.
- It works with a keyboard and a screen reader, in light and dark, and never by colour alone.

The settings file is JSON (`version`, `address`, `certificate`) in the system's settings folder
for `io.cypherbean.utxo-privacy-score`. Only you can read it (mode 0600 on macOS and Linux). It is
written to a temporary file first, then renamed.

### 3.7 Alternatives rejected

| Alternative | Why not |
| --- | --- |
| Bitcoin Core RPC | needs a password, [is not encrypted](https://github.com/bitcoin/bitcoin/blob/master/doc/JSON-RPC-interface.md), and lists an address's history only with a full rescan or the extra index |
| Approving a fingerprint on first use | you chose picking the file, which leaves nothing to click through |
| Certificate authorities | home servers sign their own certificates, and names don't match through a tunnel |
| The system's TLS library, or rustls with `ring` | three behaviours on three systems; rustls marks `ring` as deprecated |
| Servers without TLS | yours only offers TLS |
| Several requests at once | 15 times slower on Fulcrum |
| Tracing further than 5 steps | step 6 could add 1 point at most, and lookups grow with every step |
| Multiplying probabilities | looks scientific without data behind it; points that add up can be explained |
| egui, iced, Slint, Electron, a command line | you chose a window with a web-based interface; Tauri needs no bundled browser |
| npm packages | two small screens don't need them, and each one adds supply-chain risk |
| AppImage | Tauri's builder downloads three helper programs without checking them, one from a moving tag |
| Window tests on macOS | its web view has [no driver](https://v2.tauri.app/develop/tests/webdriver/); the workaround puts a test server inside the app |

### 3.8 Dependencies, and what `/kickoff` sets up

Approving this spec approves these. All were at least 7 days old on 2026-12-30.

| Package | Version | For |
| --- | --- | --- |
| `tauri`, `tauri-build` | 2.13.1, 2.8.1 | the window |
| `bitcoin` | 0.32.103 | reading transactions, IDs and scripts |
| `rustls` with `aws-lc-rs` | 0.23.49, 1.20.0 | TLS |
| `serde`, `serde_json` | 1.0.230, 1.0.157 | messages and settings |
| `rcgen` | 0.14.12 | tests only: making certificates |
| `tauri-cli`, `tauri-driver` | 2.13.1, 2.2.0 | build and test tools |
| Bitcoin Core, Fulcrum | 32.1, 2.1.4 | tests only, never shipped |

The packages that ship are under MIT, Apache-2.0, ISC or CC0-1.0. With everything they need in turn,
the app has 416 third-party packages, and 380 of them come with Tauri. Bitcoin Core and Fulcrum come
through Nix, from
`https://releases.nixos.org/nixpkgs/nixpkgs-27.05pre1153658.f4b8fa8a823e/nixexprs.tar.xz` with
`fetchTarball` hash `01md1b102l0p4r6bw922p0bjdqcrrajd978q1mcnh538mb6lcqxw`.

`/kickoff` runs before S1 and builds the frame: the workspace, a window with a box and a button
that returns a fixed text, one test that drives it on Linux, the pinned test tools, and CLAUDE.md's
blanks, with the three rules in section 4 as its invariants. It also sets the 7-day cooldown, in
Dependabot and in `.cargo/config.toml`:

```toml
[registry]
global-min-publish-age = "7 days"
```

Cloud sessions need these lines in the environment's setup script. They are part of
`.claude/cloud-setup.sh`, which holds the complete script:

```bash
( apt-get update && apt-get install -y --no-install-recommends libwebkit2gtk-4.1-dev \
  webkit2gtk-driver librsvg2-dev libxdo-dev strace xvfb || warn webkit ) &
( /root/.cargo/bin/cargo install tauri-driver --version 2.2.0 --locked || warn tauri-driver ) &
```

## 4. Security & privacy

**Three rules that always hold:**

1. The app connects only to the one server you saved. No name lookups, update checks, telemetry or
   links that open a browser.
2. Nothing about a coin reaches the disk or a log.
3. Missing data is never hidden: the score then reads "At most N" and names what is missing.
   Contradictory data counts against the coin or ends the check.

**Data touched**

| Data | Where | For how long |
| --- | --- | --- |
| The coin, its transactions and the result | memory | until the next check, or until the app closes |
| Server address and certificate | the settings file | until you choose Forget; neither is a secret |
| Passwords, keys, seeds | never asked for | |

**Trust boundaries crossed**

| Boundary | What could go wrong | Control |
| --- | --- | --- |
| App to server | something else answers on that port | exact certificate and proof of its key, before any request is sent |
| Server to app | wrong, endless or huge answers | IDs recomputed, limits on time, size and lookups, rule 3 |
| Server's text to window | text that acts as HTML or script | `textContent`, the content policy; the server's name is cut to 40 printable characters |
| Window to Rust | a broken page calls commands | five commands, no plugins, no file or shell access; a coin is at most 100 characters |
| Picked file to app | the wrong file, such as a private key | refused, and nothing from it is kept |
| Registries and GitHub to build | a tampered package or action | lockfile, cooldown, `cargo audit`, actions pinned to a commit, attestation |

**New attack surface.** One outgoing connection. The app opens no port, registers no link or file
type, and has no plugins and no updater.

**Logged and redacted.** The app writes no log. Error texts never contain the coin, an address or
an amount, so they can be pasted into a bug report. A crash prints only the place in the code. Your
server keeps its own log: Fulcrum's names the hash of an address that goes over its history limit.

**What remains**

- Your server can leave payments out of a history unnoticed, as long as the known one is there.
- On Windows, Microsoft's WebView2
  [sends its own diagnostic data](https://learn.microsoft.com/microsoft-edge/webview2/concepts/data-privacy)
  to Microsoft, and an app can't switch all of it off. If Windows lacks WebView2, our installer
  downloads it from Microsoft. Rule 1 covers our code, not that component. The README says so.
- The clipboard, screenshots, swap and the system's crash reports can keep the coin.
- Downloads are not signed by Apple or Microsoft. The
  [attestation](https://docs.github.com/en/actions/concepts/security/artifact-attestations) proves
  that GitHub built a file from this repository, not that the code is safe.
- Someone who knows your name from an exchange or a payment knows more than the score covers.

## 5. Test plan

Rules are tested with hand-built transactions. The connection is tested against a scripted TLS
server on this computer. Live tests use Bitcoin Core (regtest) and Fulcrum on Linux; they fail, not
skip, when the tools are missing. The window is driven on Linux. On macOS and Windows the first two
kinds run, and the app must start and stay open. `.claude/rules/testing.md` applies throughout.

- **Address rule**: both ends of every accepted range, and the addresses just outside; `8.8.8.8`,
  `::ffff:8.8.8.8`, `0.0.0.0`, `169.254.1.1`, `fe80::1`; a name; no port; port 0.
- **Certificate**: exact; different; right one with the wrong key; expired; version 1; two in one
  file; not PEM; over 64 kB; with a private key in it.
- **Server answers**: silent; cut off midway; over 32 MB; not JSON; an error; messages nobody
  asked for; no TLS; protocol 1.4 refused; unknown network; newest block 2 and 4 hours old.
- **Coin**: bad text; spaces around it; unknown; no such output; `OP_RETURN`; spent; unconfirmed; a
  transaction that does not match its ID.
- **Address reuse**: none; one; two; a later payment; dust only; dust and a payment; 1,000 and
  1,001 sats; paid twice by the creating transaction; a history without that transaction.
- **Moved and merged**: 1, 2, 6 and 7 funding addresses; one address twice; 400 and 401 inputs; an
  `OP_RETURN` beside the only spendable output.
- **Change**: each sign alone; each sign fitting two outputs; a tie; returned to sender, for the
  coin and for another output; amounts of 10,000 and 10,001 sats; one input; another output's
  address over the history limit, which counts as used before.
- **CoinJoin**: 1 of 50, 5 and 3; the leftover; 3 equal outputs funded from 2 addresses; 3 equal
  outputs at one address; two groups of equal outputs; no more inputs read than needed.
- **Carried over**: heavy reuse 1 to 6 steps back; the worst counts, not the sum; an end at a
  payment, a mined coin and a CoinJoin; nothing fetched twice; the stop at 30.
- **Score**: findings add up to it; never below 0 or above 99; band edges 29/30, 59/60 and 79/80.
- **"At most N"**: each cause in 3.5; and for random made-up chains (fixed seed), leaving out random
  lookups never gives a number below the full score.
- **Settings**: saved and read back; damaged; from a newer version; readable only by you; forgotten.
- **Privacy**: no file holds the coin after a check; nothing but the server is contacted; the page
  can't load from outside or open another page; no error text contains the coin.
- **Examples**: all ten in 3.4, live, and through the window.

## 6. Verification

On Linux, `scripts/verify.sh` proves the whole path and ends with an error if any step fails:

1. builds the app, and fetches the pinned Bitcoin Core and Fulcrum;
2. starts both on this computer, with a new certificate and a history limit of 1,000;
3. makes the ten example coins;
4. opens the real app, picks the certificate, connects, checks each coin, and compares score and
   findings with 3.4;
5. searches every file the app wrote for the coins, and lists its connections: only the server.

Then by hand, on each system you use: install the release, and run

```bash
gh attestation verify FILE --repo cypherbean-io/utxo-privacy-score \
  --signer-workflow cypherbean-io/utxo-privacy-score/.github/workflows/release.yml
```

Connect to your own server and check two payments you know. One to an address you had used before
should score 35 or less, and one to a new address 85. Where it differs, the findings must say why,
and must be true of that transaction.

## 7. Slices

One `/slice` session and one pull request each. The test names are the first to write; section 5
has the edge cases that go with them. Until S10, checks that don't exist yet count as missing, so
scores read "At most N".

- [x] **S1: Connect with your certificate** — enter `127.0.0.1:50002`, pick your server's
  certificate, and see the server's name or why it was refused. Loopback addresses only.
  - Depends on: none
  - Tests: "connects when the server has the picked certificate", "refuses a different
    certificate", "refuses the picked certificate without its private key", "accepts an expired
    picked certificate", "refuses a version 1 certificate and says how to make a new one",
    "refuses any address but loopback before connecting", "gives up on a silent or endless server"
  - Done when: these pass, and the driven window connects to the scripted server and names it
- [x] **S2: Allow tunnel addresses** — home network, WireGuard and Tailscale addresses work;
  public ones and names are refused.
  - Depends on: S1
  - Tests: "accepts both ends of every private range", "refuses the addresses just outside",
    "refuses a public address written as IPv6", "refuses names without looking them up"
  - Done when: these pass, and `strace` shows no connection or name lookup for a refused address
- [x] **S3: Build and start on all three systems** — every pull request is built and tested on
  macOS, Windows and Linux, and offers the app for download. The macOS build gets the free "ad-hoc"
  signature, which names nobody. Adds `.github/workflows/ci.yml`; this spec is the explicit request
  that CLAUDE.md asks for.
  - macOS permission: from macOS 15, an app needs the person's permission to connect to a local
    network address ([TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy)).
    VPN addresses don't count as local. Add `NSLocalNetworkUsageDescription` to `Info.plist`, with a
    sentence that says why the app asks. Check on a Mac what the app shows after a "no": "Nothing
    answers there. Is your tunnel running?" would mislead. Found at S2.
  - `strace` in CI: the Linux job has to install it, because `crates/electrum/tests/connect.rs` fails
    without it. Found at S2.
  - Depends on: S2
  - Tests: on each system, "the app starts and stays open" and "the running app's connections are
    listed" (expected: none, but WebView2 may show its own); `cargo audit`; `zizmor`
  - Done when: the checks pass on all three systems. Then you open a download on your own computer
    and connect to your own server
- [ ] **S4: Look up one coin** — paste a coin and see its amount, age and network, or why it can't
  be checked.
  - Depends on: S1
  - Tests: "shows the amount and age", "says when the coin is spent", "says when the transaction or
    output does not exist", "rejects a transaction that does not match its ID", "labels a test
    network and refuses an unknown one", "the page can't load from outside or open another page"
  - Done when: these pass, and the driven window shows a coin's amount and age
- [ ] **S5: Score address reuse** — the first real check: a score that says whether the coin's
  address was used before. Adds the live tests with Bitcoin Core and Fulcrum, also to CI.
  - Depends on: S4
  - Tests: "one other transaction costs 50", "two or more cost 60", "dust alone costs 10", "a stale
    mainnet server gives 'at most'"; live, "an address over the history limit does not look unused"
  - Done when: these pass. Then you check a coin of your own on your own server
- [ ] **S6: Remember the server** — the app opens ready for a coin, and can forget the server.
  - Depends on: S4
  - Tests: "opens with the saved server", "forgetting removes the file", "only you can read the
    file", "a damaged file opens the Server screen", "a file with a private key is refused and
    nothing is kept"
  - Done when: these pass, and after a restart the driven window asks only for a coin
- [ ] **S7: Recognise moved and merged coins** — mined, moved whole, and merged into one, with the
  merged addresses counted.
  - Depends on: S5
  - Tests: "a mined coin costs 15", "a coin moved whole costs 25", "one funding address used twice
    counts once", "merged addresses cost at most 25", "over 400 inputs gives 'at most'"
  - Done when: these pass, and examples 8 and 10 give their scores live
- [ ] **S8: Recognise change** — five signs tell change from a payment.
  - Depends on: S7
  - Tests: one for each sign, "a sign that fits two outputs counts for neither", "a tie is an
    ordinary payment", "an unchecked sign counts for the other outputs", "three equal outputs still
    count as not checked"
  - Done when: these pass, and examples 3 to 7 and 9 give their scores live
- [ ] **S9: Recognise CoinJoins** — equal outputs score high, and the leftover does not.
  - Depends on: S8
  - Tests: "one of 3 equal outputs costs 10", "the leftover costs 40", "three equal outputs funded
    from two addresses are not a CoinJoin", "a CoinJoin that can't be ruled out counts as one"
  - Done when: these pass, and examples 1 and 2 give their scores live
- [ ] **S10: Carry leaks over from earlier coins** — up to 5 steps back. Scores are now complete,
  and "At most" appears only when a check could not finish.
  - Depends on: S9
  - Tests: "heavy reuse 1 to 5 steps back costs 30, 15, 8, 4 and 2", "six steps back costs
    nothing", "the worst funding coin counts, not the sum", "the trace ends at payments, mined coins
    and CoinJoins", "missing lookups never give a number below the full score"
  - Done when: these pass, and all ten examples give exactly the scores in 3.4 live
- [ ] **S11: Show progress and cancel** — a long check shows how far it is, and can be stopped.
  - Depends on: S10
  - Tests: "shows how many lookups are done", "cancels within a second while the server is silent",
    "a new check starts cleanly after a cancel"
  - Done when: these pass, and the driven window cancels a check against a silent server
- [ ] **S12: Publish installers** — a version tag builds a `.dmg` for Apple silicon and Intel, a
  `-setup.exe` that needs no administrator rights, a `.deb` and an `.rpm`, with checksums and
  attestations. The README covers installing and verifying them, preparing the server, and the rules
  and their limits. The attesting job needs `id-token: write`, which `.claude/rules/ci.md` allows
  only for cloud roles; approving this spec approves that one exception.
  - Licences: each installer includes the licence texts of the third-party packages in it, because
    most of these licences require that. The packages in 3.8 bring in others under licences that 3.8
    doesn't name: BSD-3-Clause (`subtle`, parts of `aws-lc-sys`, `brotli`), Unicode-3.0 (the `icu`
    packages) and MPL-2.0 (`option-ext`, which also requires saying where to get its source code).
    Checked at S1; check again here.
  - Depends on: S3, S6, S10
  - Tests: "each installer installs and the app starts", "a tag that differs from the app's version
    is refused", `zizmor`
  - Done when: `gh attestation verify` accepts every file of a test release, and refuses a changed
    copy
- [ ] **S13: Check the examples through the real window** — `scripts/verify.sh` runs section 6,
  in cloud sessions and in CI.
  - Depends on: S6, S11
  - Tests: "every example shows its score and findings", "no file holds a pasted coin", "only the
    server is contacted"
  - Done when: `scripts/verify.sh` passes in a cloud session and in CI
- [ ] **Final: Verify the spec is fully implemented** — every item in this spec is
  checked against the code, with evidence, and the results recorded below.
  - Depends on: every numbered slice
  - Tests: the full suite, and the Verification procedure end to end
  - Done when: the Verification report shows nothing missing or different

## 8. Evidence

Checked on 2026-12-30 on a Linux cloud machine, with throwaway code that is not in the repository.

| Claim | What was seen |
| --- | --- |
| Electrum servers have the data | Fulcrum 2.1.4 and electrs 0.12.1 on regtest: a history in 0.4–3 ms, a transaction in 0.5–0.7 ms |
| Fulcrum hides long histories | limit 1,000 and 1,010 coins at one address: empty lists, no error; limit 5,000: all 1,010. electrs documents an error instead |
| One request at a time is faster | 200 transactions from Fulcrum: 198 ms one by one, 3,036 ms ten at a time |
| The certificate rule works | rustls refused a different certificate, the right one with the wrong key, and a version 1 one; Fulcrum accepted TLS 1.3 with protocol 1.4 |
| The rules fit the examples | a small model of 3.3 gave all ten scores; "at most" held in 182,364 partial checks on random chains |
| The window can be driven | Tauri 2.13.1 on Linux: typed, clicked, picked a file, read the answer |
| The page can't reach out | requests, sockets, images and frames were blocked; `strace` saw no internet address |
| A normal window leaves no coin on Linux | 7 files written, none with the pasted coin |
| Bitcoin Core alone is not enough | `scantxoutset` found 1 of the 2 coins a reused address had received |
| Only AppImage has unchecked downloads | source of `tauri-bundler` 2.11.1: `.deb` and `.rpm` download nothing, the Windows tools are checked by hash |

Checked at S3 on 2026-12-31 by tests that are in the repository, on GitHub's machines: Ubuntu 24.04,
macOS 26.7 on Apple silicon, and Windows Server 2025.

| Claim | What was seen |
| --- | --- |
| The app runs on all three systems | the packed download started and stayed open; every test for that system passed |
| It connects to nothing by itself | Linux and macOS: no connection. Windows: none by the app, one by WebView2, to `52.123.247.73:443`, which is [Microsoft's](https://learn.microsoft.com/en-us/microsoft-365/networking/urls-and-ip-address-ranges) |
| The macOS build is signed ad hoc | `codesign` accepted the unpacked app and called its signature "adhoc" |

**Not tested yet**, and where it will be: opening an unsigned download, and what the app shows after a
"no" to the macOS permission (S3, by hand); WebView2's settings (no slice yet, S3 only saw its
connections); your own server and the speed through your tunnel (S3, S5); an expired certificate (S1);
refusing to open another page (S4).

**More sources**: change signs from [round amounts](https://arxiv.org/pdf/2403.00523) and
[unnecessary inputs](https://rd.springer.com/chapter/10.1007/978-3-030-78642-7_56); Tauri on
[signing for macOS](https://v2.tauri.app/distribute/sign/macos/), including the ad-hoc signature
that Apple silicon needs; Microsoft on
[WebView2 autofill](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings4).
