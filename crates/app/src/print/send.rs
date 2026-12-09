//! Send to Printer: the sliced plate sent over the network and started.
//!
//! - Bambu Lab in LAN Only mode with Developer Mode: the `.gcode.3mf`
//!   OrcaSlicer writes goes up by FTPS (port 990, the data channel reusing
//!   the control channel's TLS session), and an MQTT message (port 8883)
//!   starts it. User `bblp`, password the printer's access code.
//! - Klipper (Moonraker): Elegoo Neptune 4, Creality Ender-3 V3 KE, K1 and
//!   others: the G-code is posted to `/server/files/upload`.
//! - OctoPrint (an Ender-3 on Marlin, with a Raspberry Pi): posted to
//!   `/api/files/local`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Bambu,
    Moonraker,
    OctoPrint,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Bambu, Kind::Moonraker, Kind::OctoPrint];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Bambu => "Bambu Lab (LAN)",
            Kind::Moonraker => "Klipper (Moonraker)",
            Kind::OctoPrint => "OctoPrint",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Bambu => "X1, P1, A1, P2S, H2D... On the printer: Settings > WLAN > LAN Only Mode and Developer Mode on. The access code is shown there too; the serial number is read from the printer.",
            Kind::Moonraker => "Elegoo Neptune 4 / Pro / Max, Creality Ender-3 V3 KE, K1, Sovol, Voron: printers with Klipper, Fluidd or Mainsail. Port 7125 unless set otherwise.",
            Kind::OctoPrint => "A printer (as an Ender-3 on Marlin) run by OctoPrint. The API key is in OctoPrint: Settings > Application Keys.",
        }
    }

    /// The `.gcode.3mf` of OrcaSlicer, not plain G-code.
    pub fn wants_3mf(self) -> bool {
        self == Kind::Bambu
    }
}

/// A printer on the network.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub name: String,
    pub kind: Kind,
    /// IP address or host name.
    pub host: String,
    /// 0: the usual one.
    pub port: u16,
    /// Bambu: the serial number (for its MQTT topics); empty: read from the
    /// printer's certificate.
    pub serial: String,
    /// Bambu: the access code; Moonraker or OctoPrint: the API key.
    pub code: String,
    /// Bambu printers after the P1 and X1 (P2S, H2D, H2S) take `ftp:///`.
    pub newer: bool,
}

impl Connection {
    fn port_or(&self, usual: u16) -> u16 {
        if self.port == 0 { usual } else { self.port }
    }

    /// What is missing before it can be used.
    pub fn missing(&self) -> Option<&'static str> {
        if self.host.trim().is_empty() {
            return Some("the printer's IP address");
        }
        match self.kind {
            Kind::Bambu if self.code.trim().is_empty() => Some("the access code"),
            Kind::OctoPrint if self.code.trim().is_empty() => Some("the API key"),
            _ => None,
        }
    }
}

/// How a print is started.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub start: bool,
    pub bed_leveling: bool,
    pub flow_cali: bool,
    pub timelapse: bool,
    pub use_ams: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { start: true, bed_leveling: true, flow_cali: false, timelapse: false, use_ams: false }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub printers: Vec<Connection>,
    pub last: usize,
    pub options: Options,
}

fn saved_file() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("printers.json"))
}

/// Read once, then kept: the panel asks every frame.
static SAVED: Mutex<Option<Saved>> = Mutex::new(None);

pub fn saved() -> Saved {
    let mut kept = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    kept.get_or_insert_with(|| saved_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()).clone()
}

/// The Bambu Lab printer filaments are read from: the one chosen last
/// when it is one, else the first.
pub fn bambu() -> Option<Connection> {
    let s = saved();
    s.printers.get(s.last).filter(|c| c.kind == Kind::Bambu).or_else(|| s.printers.iter().find(|c| c.kind == Kind::Bambu)).cloned()
}

pub fn save(s: &Saved) {
    *SAVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    if let Some(f) = saved_file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_string_pretty(s).unwrap_or_default());
    }
}

/// A name a printer's file system takes.
pub fn file_name(name: &str, kind: Kind) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect();
    let n = if n.trim_matches('_').is_empty() { "Mendy".to_string() } else { n };
    if kind.wants_3mf() { format!("{n}.gcode.3mf") } else { format!("{n}.gcode") }
}

/// The Send to Printer window.
pub struct SendUi {
    pub saved: Saved,
    /// A printer being added (None) or changed (its place), and its fields.
    pub edit: Option<(Option<usize>, Connection)>,
    pub job: Option<Sending>,
    pub said: Option<Result<String, String>>,
}

impl SendUi {
    pub fn new() -> SendUi {
        let saved = saved();
        let edit = saved.printers.is_empty().then(|| (None, Connection { name: "My printer".into(), ..Default::default() }));
        SendUi { saved, edit, job: None, said: None }
    }

    pub fn chosen(&self) -> Option<&Connection> {
        self.saved.printers.get(self.saved.last)
    }
}

/// A spool in a Bambu Lab printer: in an AMS or on the back (external).
#[derive(Clone, Debug, PartialEq)]
pub struct Tray {
    /// unit * 4 + tray; 254 the external spool.
    pub slot: i32,
    /// "PLA", "PETG-CF"...
    pub kind: String,
    /// Bambu Lab's filament id ("GFA00"), when the spool says it.
    pub id: String,
    /// "PLA Basic", when known.
    pub brand: String,
    /// "#RRGGBB".
    pub colour: String,
}

impl Tray {
    /// "AMS 1 slot 2" as on the printer (A2), or "External spool".
    pub fn place(&self) -> String {
        slot_name(self.slot)
    }
}

pub fn slot_name(slot: i32) -> String {
    match slot {
        254 | 255 => "External spool".into(),
        s if (0..16).contains(&s) => format!("AMS {} slot {}  ({}{})", s / 4 + 1, s % 4 + 1, (b'A' + (s / 4) as u8) as char, s % 4 + 1),
        s if (16..24).contains(&s) => format!("AMS HT {}", s - 15),
        _ => "Not set".into(),
    }
}

/// The spools a printer's report names, AMS first.
pub fn trays_of(report: &serde_json::Value) -> Vec<Tray> {
    let p = &report["print"];
    let text = |v: &serde_json::Value| match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let tray = |slot: i32, t: &serde_json::Value| -> Option<Tray> {
        let kind = text(&t["tray_type"]);
        if kind.is_empty() || kind == "Empty" {
            return None;
        }
        let c = text(&t["tray_color"]);
        let colour = if c.len() >= 6 && c[..6].chars().all(|x| x.is_ascii_hexdigit()) { format!("#{}", &c[..6].to_uppercase()) } else { "#808080".into() };
        Some(Tray { slot, kind, id: text(&t["tray_info_idx"]), brand: text(&t["tray_sub_brands"]), colour })
    };
    let mut out = vec![];
    for unit in p["ams"]["ams"].as_array().into_iter().flatten() {
        let u: i32 = text(&unit["id"]).parse().unwrap_or(0);
        for t in unit["tray"].as_array().into_iter().flatten() {
            let k: i32 = text(&t["id"]).parse().unwrap_or(0);
            // AMS HT units are 128 on; their one slot is 16 on.
            let slot = if u >= 128 { 16 + (u - 128) } else { u * 4 + k };
            out.extend(tray(slot, t));
        }
    }
    if let Some(t) = p.get("vt_tray") {
        out.extend(tray(254, t));
    }
    out
}

/// Asks a Bambu Lab printer which spools it has.
fn read_trays(c: &Connection) -> Result<Vec<Tray>, String> {
    if let Some(m) = c.missing() {
        return Err(format!("Enter {m} of {}.", c.name));
    }
    let (mut s, serial) = mqtt_connect(c)?;
    s.write_all(&mqtt_subscribe_packet(&format!("device/{serial}/report"))).map_err(|e| e.to_string())?;
    let ask = serde_json::json!({"pushing": {"sequence_id": "0", "command": "pushall"}}).to_string();
    s.write_all(&mqtt_publish_packet(&format!("device/{serial}/request"), ask.as_bytes())).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
    s.sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let mut found = None;
    while std::time::Instant::now() < until {
        let Ok((head, rest)) = mqtt_read(&mut s) else { continue };
        if head >> 4 != 3 || rest.len() < 2 {
            continue;
        }
        let t = u16::from_be_bytes([rest[0], rest[1]]) as usize;
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(rest.get(2 + t..).unwrap_or_default()) else { continue };
        // The whole status, not one of the small updates.
        if v["print"].get("ams").is_some() || v["print"].get("vt_tray").is_some() {
            found = Some(trays_of(&v));
            break;
        }
    }
    let _ = s.write_all(&[0xE0, 0x00]);
    let _ = s.flush();
    found.ok_or_else(|| "The printer did not say what is loaded. Try again in a moment.".into())
}

pub struct Reading {
    rx: Mutex<Receiver<Result<Vec<Tray>, String>>>,
    pub from: String,
}

impl Reading {
    pub fn done(&self) -> Option<Result<Vec<Tray>, String>> {
        self.rx.lock().ok()?.try_recv().ok()
    }
}

/// Reads the spools of a Bambu Lab printer on a thread.
pub fn read_loaded(c: Connection) -> Reading {
    let (tx, rx) = channel();
    let from = c.name.clone();
    let _ = std::thread::Builder::new().name("read ams".into()).spawn(move || {
        let _ = tx.send(read_trays(&c));
    });
    Reading { rx: Mutex::new(rx), from }
}

// ---- running on a thread ----

pub struct Sending {
    pub told: Arc<Mutex<String>>,
    rx: Mutex<Receiver<Result<String, String>>>,
    pub what: &'static str,
}

impl Sending {
    pub fn done(&self) -> Option<Result<String, String>> {
        self.rx.lock().ok()?.try_recv().ok()
    }

    pub fn told(&self) -> String {
        self.told.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

fn spawn(what: &'static str, work: impl FnOnce(&dyn Fn(&str)) -> Result<String, String> + Send + 'static) -> Sending {
    let (tx, rx) = channel();
    let told = Arc::new(Mutex::new(String::new()));
    let t = told.clone();
    let _ = std::thread::Builder::new().name("send to printer".into()).spawn(move || {
        let tell = move |s: &str| {
            if let Ok(mut x) = t.lock() {
                *x = s.to_string();
            }
        };
        let _ = tx.send(work(&tell));
    });
    Sending { told, rx: Mutex::new(rx), what }
}

/// Sends a file to a printer, and starts it if asked.
/// `mapping`: the AMS slot of each filament (Bambu Lab, with Use AMS).
pub fn start(c: Connection, file: PathBuf, name: String, o: Options, mapping: Vec<i32>) -> Sending {
    spawn("Sending to the printer", move |tell| send(&c, &file, &name, o, &mapping, tell))
}

/// Asks the printer whether it answers, with these settings.
pub fn test(c: Connection) -> Sending {
    spawn("Connecting", move |tell| check(&c, tell))
}

pub fn send(c: &Connection, file: &Path, name: &str, o: Options, mapping: &[i32], tell: &dyn Fn(&str)) -> Result<String, String> {
    if let Some(m) = c.missing() {
        return Err(format!("Enter {m} of {}.", c.name));
    }
    let bytes = std::fs::read(file).map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
    match c.kind {
        Kind::Bambu => {
            tell("Uploading");
            ftps_upload(c, name, &bytes, tell)?;
            if !o.start {
                return Ok(format!("{name} is on {}'s storage.", c.name));
            }
            tell("Starting the print");
            let said = mqtt_print(c, name, o, mapping)?;
            Ok(said.unwrap_or_else(|| format!("{name} was sent to {}, and it was asked to print.", c.name)))
        }
        Kind::Moonraker => {
            tell("Uploading");
            let url = format!("{}/server/files/upload", base(c, 7125));
            let mut fields = vec![("root", "gcodes".to_string())];
            if o.start {
                fields.push(("print", "true".to_string()));
            }
            post_file(&url, c, &fields, name, &bytes)?;
            Ok(if o.start { format!("{name} is printing on {}.", c.name) } else { format!("{name} is on {}.", c.name) })
        }
        Kind::OctoPrint => {
            tell("Uploading");
            let url = format!("{}/api/files/local", base(c, 80));
            let mut fields = vec![];
            if o.start {
                fields.push(("select", "true".to_string()));
                fields.push(("print", "true".to_string()));
            }
            post_file(&url, c, &fields, name, &bytes)?;
            Ok(if o.start { format!("{name} is printing on {}.", c.name) } else { format!("{name} is on {}.", c.name) })
        }
    }
}

fn check(c: &Connection, tell: &dyn Fn(&str)) -> Result<String, String> {
    if let Some(m) = c.missing() {
        return Err(format!("Enter {m}."));
    }
    match c.kind {
        Kind::Bambu => {
            tell("Connecting to the printer");
            let (mut s, serial) = mqtt_connect(c)?;
            let _ = s.write_all(&[0xE0, 0x00]);
            let _ = s.flush();
            Ok(format!("The printer answered: the access code is right. Serial number {serial}."))
        }
        Kind::Moonraker => {
            let text = get(&format!("{}/printer/info", base(c, 7125)), c)?;
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let state = v["result"]["state"].as_str().unwrap_or("?");
            Ok(format!("Klipper answered ({state})."))
        }
        Kind::OctoPrint => {
            let text = get(&format!("{}/api/version", base(c, 80)), c)?;
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            Ok(format!("OctoPrint {} answered.", v["server"].as_str().unwrap_or("")))
        }
    }
}

// ---- HTTP: Moonraker and OctoPrint ----

fn base(c: &Connection, usual: u16) -> String {
    let h = c.host.trim().trim_end_matches('/');
    let h = h.strip_prefix("http://").unwrap_or(h);
    // A port written with the address wins.
    if h.contains(':') && !h.contains("::") { format!("http://{h}") } else { format!("http://{h}:{}", c.port_or(usual)) }
}

fn agent() -> ureq::Agent {
    let s = Duration::from_secs;
    ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(s(8))).timeout_per_read(Some(s(60))).timeout_per_write(Some(s(300))).user_agent("mendy-cad").build().new_agent()
}

fn http_error(e: ureq::Error, url: &str) -> String {
    match e {
        ureq::Error::HostNotFound => format!("{url} was not found. Is the address right?"),
        ureq::Error::Io(e) => format!("The printer did not answer at {url} ({e}). Is it on, and on this network?"),
        ureq::Error::Timeout(_) => format!("The printer did not answer at {url} in time."),
        e => format!("{url}: {e}"),
    }
}

fn status_error(code: u16, text: &str) -> String {
    let what = match code {
        401 | 403 => "The printer refused the API key",
        404 => "That address is not one of this kind of printer",
        409 => "The printer is busy (printing already?)",
        _ => "The printer said no",
    };
    let said: String = text.chars().take(200).collect();
    format!("{what} ({code}). {said}")
}

fn get(url: &str, c: &Connection) -> Result<String, String> {
    let mut r = agent().get(url);
    if !c.code.trim().is_empty() {
        r = r.header("X-Api-Key", c.code.trim());
    }
    let mut r = r.call().map_err(|e| http_error(e, url))?;
    let text = r.body_mut().read_to_string().unwrap_or_default();
    match r.status().as_u16() {
        200 => Ok(text),
        n => Err(status_error(n, &text)),
    }
}

/// A form with fields and one file.
pub fn multipart(boundary: &str, fields: &[(&str, String)], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut b = vec![];
    for (k, v) in fields {
        b.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    b.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    b.extend(bytes);
    b.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    b
}

fn post_file(url: &str, c: &Connection, fields: &[(&str, String)], name: &str, bytes: &[u8]) -> Result<(), String> {
    let boundary = format!("----MendyCad{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(7));
    let body = multipart(&boundary, fields, name, bytes);
    let mut r = agent().post(url).header("Content-Type", format!("multipart/form-data; boundary={boundary}"));
    if !c.code.trim().is_empty() {
        r = r.header("X-Api-Key", c.code.trim());
    }
    let mut r = r.send(&body[..]).map_err(|e| http_error(e, url))?;
    let text = r.body_mut().read_to_string().unwrap_or_default();
    match r.status().as_u16() {
        200 | 201 => Ok(()),
        n => Err(status_error(n, &text)),
    }
}

// ---- TLS for Bambu ----

/// Bambu printers have certificates of their own maker, not of a known
/// one: on the local network, the access code is what is checked. Some are
/// X.509 version 1, which the signature check cannot read; as the
/// certificate is not trusted anyway, such a signature is taken as it is.
/// The certificate's common name is the printer's serial number: kept.
#[derive(Debug)]
struct AnyCertificate(Arc<rustls::crypto::CryptoProvider>, Arc<std::sync::Mutex<Option<String>>>);

impl AnyCertificate {
    fn checked(r: Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error>) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        match r {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::Other(_) | rustls::CertificateError::BadEncoding)) => Ok(rustls::client::danger::HandshakeSignatureValid::assertion()),
            r => r,
        }
    }
}

impl rustls::client::danger::ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(&self, cert: &rustls::pki_types::CertificateDer<'_>, _: &[rustls::pki_types::CertificateDer<'_>], _: &rustls::pki_types::ServerName<'_>, _: &[u8], _: rustls::pki_types::UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        *self.1.lock().unwrap() = common_name(cert);
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Self::checked(rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms))
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Self::checked(rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms))
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// One TLS setup for both FTP channels: the data channel must resume the
/// control channel's session, as the printer's FTP server asks.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    Ok(tls_config_seen()?.0)
}

/// The setup, and where the common name of the printer's certificate is put.
fn tls_config_seen() -> Result<(Arc<rustls::ClientConfig>, Arc<std::sync::Mutex<Option<String>>>), String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let seen = Arc::new(std::sync::Mutex::new(None));
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider, seen.clone())))
        .with_no_client_auth();
    Ok((Arc::new(config), seen))
}

/// The common name of a certificate's subject (the last one in it; the
/// issuer's comes first), when it is short text.
pub fn common_name(der: &[u8]) -> Option<String> {
    const CN: [u8; 5] = [0x06, 0x03, 0x55, 0x04, 0x03];
    let at = der.windows(5).rposition(|w| w == CN)? + 5;
    let (tag, len) = (*der.get(at)?, *der.get(at + 1)? as usize);
    if !matches!(tag, 0x0c | 0x13 | 0x16) || len >= 0x80 {
        return None;
    }
    let text = std::str::from_utf8(der.get(at + 2..at + 2 + len)?).ok()?.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// A serial number as Bambu Lab's: letters and digits only.
fn serial_like(s: &str) -> bool {
    s.len() >= 8 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

type Tls = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;

fn tcp(host: &str, port: u16) -> Result<TcpStream, String> {
    let addr = (host, port).to_socket_addrs().map_err(|e| format!("{host} was not found ({e}).", host = host))?.next().ok_or_else(|| format!("{host} was not found."))?;
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(8)).map_err(|e| format!("The printer did not answer at {host}:{port} ({e}). Is it on, on this network, and in LAN Only mode with Developer Mode?"))?;
    s.set_read_timeout(Some(Duration::from_secs(30))).ok();
    s.set_write_timeout(Some(Duration::from_secs(60))).ok();
    s.set_nodelay(true).ok();
    Ok(s)
}

fn tls(config: &Arc<rustls::ClientConfig>, host: &str, port: u16) -> Result<Tls, String> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| format!("{host}: {e}"))?;
    let conn = rustls::ClientConnection::new(config.clone(), name).map_err(|e| e.to_string())?;
    let mut s = rustls::StreamOwned::new(conn, tcp(host, port)?);
    while s.conn.is_handshaking() {
        s.conn.complete_io(&mut s.sock).map_err(|e| format!("No secure connection to {host}:{port} ({e})."))?;
    }
    Ok(s)
}

/// The ports of a Bambu printer (FTPS, MQTT); MENDY_BAMBU_PORTS="9990,18883"
/// moves them, for a test printer on this computer.
fn bambu_ports() -> (u16, u16) {
    let given = std::env::var("MENDY_BAMBU_PORTS").ok().and_then(|v| {
        let (a, b) = v.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    given.unwrap_or((990, 8883))
}

// ---- FTPS upload (Bambu) ----

/// The reply to an FTP command: its code and text (the last line).
fn ftp_reply(r: &mut BufReader<Tls>) -> Result<(u16, String), String> {
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| format!("The printer's FTP stopped answering ({e}).")).map(|n| n == 0)? {
            return Err("The printer closed the FTP connection.".into());
        }
        // The last line of a reply: "123 text"; others are "123-text" or text.
        let b = line.as_bytes();
        if b.len() >= 4 && b[..3].iter().all(u8::is_ascii_digit) && b[3] == b' ' {
            return Ok((line[..3].parse().unwrap_or(0), line[4..].trim_end().to_string()));
        }
    }
}

fn ftp(r: &mut BufReader<Tls>, cmd: &str, want: &[u16]) -> Result<String, String> {
    r.get_mut().write_all(format!("{cmd}\r\n").as_bytes()).and_then(|_| r.get_mut().flush()).map_err(|e| e.to_string())?;
    let (code, text) = ftp_reply(r)?;
    if !want.contains(&code) {
        let what = cmd.split(' ').next().unwrap_or(cmd);
        if what == "PASS" && code == 530 {
            return Err("The printer refused the access code. It is on the printer's screen: Settings > WLAN (it changes when LAN Only mode is turned on).".into());
        }
        return Err(format!("The printer's FTP refused {what}: {code} {text}"));
    }
    Ok(text)
}

/// The port of "227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)".
pub fn pasv_port(text: &str) -> Option<u16> {
    let inner = text.split('(').nth(1)?.split(')').next()?;
    let n: Vec<u16> = inner.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    (n.len() == 6).then(|| n[4] * 256 + n[5])
}

fn ftps_upload(c: &Connection, name: &str, bytes: &[u8], tell: &dyn Fn(&str)) -> Result<(), String> {
    let host = c.host.trim();
    let config = tls_config()?;
    let mut r = BufReader::new(tls(&config, host, bambu_ports().0)?);
    let (code, text) = ftp_reply(&mut r)?;
    if code != 220 {
        return Err(format!("The printer's FTP said {code} {text}"));
    }
    ftp(&mut r, "USER bblp", &[331, 230])?;
    ftp(&mut r, &format!("PASS {}", c.code.trim()), &[230, 202])?;
    ftp(&mut r, "PBSZ 0", &[200])?;
    ftp(&mut r, "PROT P", &[200])?;
    ftp(&mut r, "TYPE I", &[200])?;
    let pasv = ftp(&mut r, "PASV", &[227])?;
    let port = pasv_port(&pasv).ok_or_else(|| format!("The printer's FTP gave no data port: {pasv}"))?;
    // The data channel: opened, the command sent, then made secure with
    // the same session.
    let data = tcp(host, port)?;
    ftp(&mut r, &format!("STOR {name}"), &[150, 125])?;
    let sname = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(config.clone(), sname).map_err(|e| e.to_string())?;
    let mut d = rustls::StreamOwned::new(conn, data);
    let total = bytes.len().max(1);
    for (k, chunk) in bytes.chunks(64 * 1024).enumerate() {
        d.write_all(chunk).map_err(|e| format!("The upload stopped ({e}). If the printer asks for the TLS session to be reused, update its firmware."))?;
        tell(&format!("Uploading {}%", ((k + 1) * 64 * 1024).min(total) * 100 / total));
    }
    d.conn.send_close_notify();
    d.flush().map_err(|e| e.to_string())?;
    let _ = d.conn.complete_io(&mut d.sock);
    let _ = d.sock.shutdown(std::net::Shutdown::Write);
    // Read what is left (its close_notify) before the stream goes.
    let mut rest = [0u8; 256];
    let _ = d.read(&mut rest);
    drop(d);
    let (code, text) = ftp_reply(&mut r)?;
    if code != 226 && code != 250 {
        return Err(format!("The printer did not keep the file: {code} {text}"));
    }
    let _ = ftp(&mut r, "QUIT", &[221]);
    Ok(())
}

// ---- MQTT (Bambu) ----

fn mqtt_string(b: &mut Vec<u8>, s: &str) {
    b.extend((s.len() as u16).to_be_bytes());
    b.extend(s.as_bytes());
}

/// A packet: its type byte, its remaining length, and the rest.
pub fn mqtt_packet(head: u8, rest: &[u8]) -> Vec<u8> {
    let mut b = vec![head];
    let mut n = rest.len();
    loop {
        let mut byte = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            byte |= 0x80;
        }
        b.push(byte);
        if n == 0 {
            break;
        }
    }
    b.extend(rest);
    b
}

pub fn mqtt_connect_packet(client: &str, user: &str, password: &str) -> Vec<u8> {
    let mut v = vec![];
    mqtt_string(&mut v, "MQTT");
    v.push(4); // 3.1.1
    v.push(0xC2); // user, password, clean session
    v.extend(60u16.to_be_bytes());
    mqtt_string(&mut v, client);
    mqtt_string(&mut v, user);
    mqtt_string(&mut v, password);
    mqtt_packet(0x10, &v)
}

pub fn mqtt_publish_packet(topic: &str, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![];
    mqtt_string(&mut v, topic);
    v.extend(payload);
    mqtt_packet(0x30, &v)
}

fn mqtt_subscribe_packet(topic: &str) -> Vec<u8> {
    let mut v = 1u16.to_be_bytes().to_vec();
    mqtt_string(&mut v, topic);
    v.push(0);
    mqtt_packet(0x82, &v)
}

/// One packet read: its type byte and the rest.
fn mqtt_read(s: &mut Tls) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 1];
    s.read_exact(&mut head)?;
    let (mut n, mut shift) = (0usize, 0);
    loop {
        let mut b = [0u8; 1];
        s.read_exact(&mut b)?;
        n |= ((b[0] & 0x7f) as usize) << shift;
        shift += 7;
        if b[0] & 0x80 == 0 || shift > 21 {
            break;
        }
    }
    let mut rest = vec![0u8; n];
    s.read_exact(&mut rest)?;
    Ok((head[0], rest))
}

/// Connected and logged in; with the serial number given, or else the one
/// in the printer's certificate.
fn mqtt_connect(c: &Connection) -> Result<(Tls, String), String> {
    let (config, seen) = tls_config_seen()?;
    let mut s = tls(&config, c.host.trim(), bambu_ports().1)?;
    let serial = match c.serial.trim() {
        "" => seen.lock().unwrap().clone().filter(|n| serial_like(n)).ok_or("The printer's serial number could not be read from it: enter it (Settings > Device on the printer).")?,
        given => given.to_string(),
    };
    let id = format!("mendy-cad-{}", std::process::id());
    s.write_all(&mqtt_connect_packet(&id, "bblp", c.code.trim())).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
    let (head, rest) = mqtt_read(&mut s).map_err(|e| format!("The printer did not answer on MQTT ({e}). Is Developer Mode on?"))?;
    if head >> 4 != 2 || rest.len() < 2 {
        return Err("The printer answered MQTT with something unexpected.".into());
    }
    match rest[1] {
        0 => Ok((s, serial)),
        4 | 5 => Err("The printer refused the access code. It is on the printer's screen: Settings > WLAN.".into()),
        n => Err(format!("The printer refused the connection ({n}).")),
    }
}

/// The message that prints a `.gcode.3mf` on the printer's storage.
pub fn print_message(c: &Connection, name: &str, o: Options, mapping: &[i32]) -> serde_json::Value {
    let url = if c.newer { format!("ftp:///{name}") } else { format!("file:///sdcard/{name}") };
    let title = name.trim_end_matches(".gcode.3mf");
    serde_json::json!({ "print": {
        "sequence_id": "0",
        "command": "project_file",
        "param": "Metadata/plate_1.gcode",
        "url": url,
        "subtask_name": title,
        "project_id": "0", "profile_id": "0", "task_id": "0", "subtask_id": "0",
        "bed_type": "auto",
        "timelapse": o.timelapse,
        "bed_leveling": o.bed_leveling,
        "auto_bed_leveling": if o.bed_leveling { 1 } else { 0 },
        "flow_cali": o.flow_cali,
        "extrude_cali_flag": if o.flow_cali { 1 } else { 0 },
        "vibration_cali": false,
        "layer_inspect": false,
        "use_ams": o.use_ams,
        "ams_mapping": if o.use_ams && !mapping.is_empty() { mapping.to_vec() } else { vec![0] },
    }})
}

/// Starts the print; what the printer answered to it, when it did.
fn mqtt_print(c: &Connection, name: &str, o: Options, mapping: &[i32]) -> Result<Option<String>, String> {
    let (mut s, serial) = mqtt_connect(c)?;
    s.write_all(&mqtt_subscribe_packet(&format!("device/{serial}/report"))).map_err(|e| e.to_string())?;
    let msg = print_message(c, name, o, mapping).to_string();
    s.write_all(&mqtt_publish_packet(&format!("device/{serial}/request"), msg.as_bytes())).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
    // Its answer to the command, for a few seconds.
    s.sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let until = std::time::Instant::now() + Duration::from_secs(8);
    let mut answer = None;
    while std::time::Instant::now() < until {
        let Ok((head, rest)) = mqtt_read(&mut s) else { continue };
        if head >> 4 != 3 || rest.len() < 2 {
            continue;
        }
        let t = u16::from_be_bytes([rest[0], rest[1]]) as usize;
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(rest.get(2 + t..).unwrap_or_default()) else { continue };
        if v["print"]["command"] == "project_file" {
            let result = v["print"]["result"].as_str().unwrap_or("").to_lowercase();
            let reason = v["print"]["reason"].as_str().unwrap_or("").to_string();
            answer = Some(if result == "success" || result.is_empty() {
                Ok(format!("{} is printing {}.", c.name, name.trim_end_matches(".gcode.3mf")))
            } else {
                Err(format!("The printer did not start it: {result} {reason}"))
            });
            break;
        }
    }
    let _ = s.write_all(&[0xE0, 0x00]);
    let _ = s.flush();
    answer.transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mqtt_packets_are_made_as_the_standard_says() {
        let p = mqtt_connect_packet("id", "bblp", "12345678");
        assert_eq!(p[0], 0x10);
        assert_eq!(p[1] as usize, p.len() - 2);
        assert_eq!(&p[2..8], b"\x00\x04MQTT");
        assert_eq!((p[8], p[9]), (4, 0xC2));
        assert!(p.ends_with(b"\x00\x04bblp\x00\x0812345678"));
        // A long message takes a remaining length of two bytes.
        let p = mqtt_publish_packet("t", &[b'x'; 300]);
        assert_eq!(&p[..3], &[0x30, (303 % 128) as u8 | 0x80, (303 / 128) as u8]);
        assert_eq!(p.len(), 3 + 303);
    }

    #[test]
    fn the_serial_number_is_the_common_name() {
        // The subject's name comes after the issuer's.
        let name = |n: &[u8]| [&[0x31, n.len() as u8 + 9, 0x30, n.len() as u8 + 7, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, n.len() as u8][..], n].concat();
        let der = [&[0x30, 0x00][..], &name(b"BBL Device CA"), &[0x05, 0x00], &name(b"01P00A123456789")].concat();
        assert_eq!(common_name(&der).as_deref(), Some("01P00A123456789"));
        assert!(serial_like("01P00A123456789") && !serial_like("BBL Device CA"));
        assert_eq!(common_name(&[1, 2, 3]), None);
    }

    #[test]
    fn a_bambu_print_message_names_its_file() {
        let mut c = Connection { name: "P1S".into(), serial: "01P".into(), ..Default::default() };
        let m = print_message(&c, "Part.gcode.3mf", Options::default(), &[]);
        assert_eq!(m["print"]["url"], "file:///sdcard/Part.gcode.3mf");
        assert_eq!(m["print"]["param"], "Metadata/plate_1.gcode");
        assert_eq!(m["print"]["subtask_name"], "Part");
        assert_eq!(m["print"]["bed_leveling"], true);
        c.newer = true;
        assert_eq!(print_message(&c, "Part.gcode.3mf", Options::default(), &[])["print"]["url"], "ftp:///Part.gcode.3mf");
    }

    #[test]
    fn the_spools_of_an_ams_are_read() {
        let report = serde_json::json!({"print": {
            "ams": {"ams": [
                {"id": "0", "tray": [
                    {"id": "0", "tray_type": "PLA", "tray_info_idx": "GFA00", "tray_sub_brands": "PLA Basic", "tray_color": "FFFF00FF"},
                    {"id": "1"},
                    {"id": "2", "tray_type": "PETG", "tray_info_idx": "GFG99", "tray_color": "0A2989FF"},
                    {"id": "3", "tray_type": ""}]},
                {"id": "1", "tray": [{"id": "1", "tray_type": "ABS", "tray_color": "000000FF"}]}]},
            "vt_tray": {"id": "254", "tray_type": "TPU", "tray_info_idx": "GFU99", "tray_color": "FF0000FF"}}});
        let t = trays_of(&report);
        let got: Vec<(i32, &str, &str)> = t.iter().map(|t| (t.slot, t.kind.as_str(), t.colour.as_str())).collect();
        assert_eq!(got, vec![(0, "PLA", "#FFFF00"), (2, "PETG", "#0A2989"), (5, "ABS", "#000000"), (254, "TPU", "#FF0000")]);
        assert_eq!(t[0].id, "GFA00");
        assert_eq!(t[2].place(), "AMS 2 slot 2  (B2)");
        assert_eq!(t[3].place(), "External spool");
        // The slots go into the print message, with Use AMS.
        let c = Connection::default();
        let o = Options { use_ams: true, ..Default::default() };
        assert_eq!(print_message(&c, "a.gcode.3mf", o, &[2, 0])["print"]["ams_mapping"], serde_json::json!([2, 0]));
    }

    #[test]
    fn ftp_passive_ports_and_names_are_read() {
        assert_eq!(pasv_port("Entering Passive Mode (192,168,1,20,195,80)."), Some(195 * 256 + 80));
        assert_eq!(pasv_port("no"), None);
        assert_eq!(file_name("Bracket v2 (final)", Kind::Bambu), "Bracket_v2__final_.gcode.3mf");
        assert_eq!(file_name("", Kind::Moonraker), "Mendy.gcode");
    }

    /// Against a pretend Bambu printer (FTPS that wants its TLS session
    /// reused, MQTT): fake_bambu.py in this folder, started first with
    /// MENDY_BAMBU_PORTS set to its two ports.
    #[test]
    #[ignore]
    fn a_plate_is_sent_to_a_bambu_printer() {
        let dir = std::env::temp_dir().join(format!("mendy-send-b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.gcode.3mf");
        std::fs::write(&file, vec![7u8; 300_000]).unwrap();
        let mut c = Connection { name: "P1S".into(), kind: Kind::Bambu, host: "127.0.0.1".into(), code: "12345678".into(), ..Default::default() };
        // No serial number given: the one in the printer's certificate.
        assert_eq!(mqtt_connect(&c).unwrap().1, "01P00TEST");
        let trays = read_trays(&c).unwrap();
        assert_eq!(trays.iter().map(|t| (t.slot, t.kind.as_str(), t.colour.as_str())).collect::<Vec<_>>(), [(0, "PLA", "#F4EE2A"), (1, "PETG", "#0A2989")]);
        let o = Options { use_ams: true, ..Options::default() };
        let said = send(&c, &file, "Bracket.gcode.3mf", o, &[1, 0], &|_| {}).unwrap();
        assert!(said.contains("printing"), "{said}");
        c.code = "wrong".into();
        let e = send(&c, &file, "Bracket.gcode.3mf", Options::default(), &[], &|_| {}).unwrap_err();
        assert!(e.contains("access code"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Moonraker of a few lines: what it was sent.
    fn fake_printer(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut got = vec![];
            let mut buf = [0u8; 4096];
            loop {
                let n = s.read(&mut buf).unwrap_or(0);
                got.extend(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                let Some(end) = text.find("\r\n\r\n") else {
                    if n == 0 { return text } else { continue }
                };
                let len: usize = text[..end].lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0))).unwrap_or(0);
                if n == 0 || got.len() >= end + 4 + len {
                    let _ = s.write_all(format!("HTTP/1.1 {answer}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").as_bytes());
                    return text;
                }
            }
        });
        (addr, h)
    }

    #[test]
    fn gcode_is_posted_to_moonraker_and_printed() {
        let (addr, h) = fake_printer("201 Created");
        let dir = std::env::temp_dir().join(format!("mendy-send-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.gcode");
        std::fs::write(&file, "G28\nG1 X10\n").unwrap();
        let c = Connection { name: "Neptune 4 Max".into(), kind: Kind::Moonraker, host: addr, ..Default::default() };
        let said = send(&c, &file, "Bracket.gcode", Options::default(), &[], &|_| {}).unwrap();
        assert!(said.contains("printing"), "{said}");
        let got = h.join().unwrap();
        assert!(got.starts_with("POST /server/files/upload "), "{got}");
        assert!(got.contains("name=\"print\"\r\n\r\ntrue") && got.contains("name=\"root\"\r\n\r\ngcodes"));
        assert!(got.contains("filename=\"Bracket.gcode\"") && got.contains("G28\nG1 X10\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_api_key_is_said_plainly() {
        let (addr, h) = fake_printer("403 Forbidden");
        let dir = std::env::temp_dir().join(format!("mendy-send-o-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.gcode");
        std::fs::write(&file, "G28\n").unwrap();
        let c = Connection { name: "Ender".into(), kind: Kind::OctoPrint, host: addr, code: "wrong".into(), ..Default::default() };
        let e = send(&c, &file, "a.gcode", Options::default(), &[], &|_| {}).unwrap_err();
        assert!(e.contains("API key"), "{e}");
        let got = h.join().unwrap();
        assert!(got.starts_with("POST /api/files/local ") && got.to_lowercase().contains("x-api-key: wrong"), "{got}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
