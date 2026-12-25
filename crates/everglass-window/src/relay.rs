//! A way to an HTTP proxy that wants a password, for a web view that can't give it one.
//!
//! WebKitGTK's network library, libsoup, takes a password with the address of the proxy. But when the proxy then asks for it,
//! libsoup asks for the proxy's own address and forgets the one it was for. So the web view goes through SOCKS to here, on this
//! computer, and from here each connection goes to the real proxy with `CONNECT`, as macOS does it. Only who knows a secret made
//! for this run gets in: other programs and users of the computer don't get to the proxy this way.

use std::io::{Error, Read, Result, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use everglass_core::Through;

/// How long either side may take to say what it wants.
const PATIENCE: Duration = Duration::from_secs(20);

/// An open one. It stays open for as long as the app runs, as a kept profile goes on using it.
#[derive(Clone)]
pub struct Relay {
    port: u16,
    /// The name and the password for it.
    secret: (String, String),
    trouble: Arc<Mutex<Trouble>>,
}

#[derive(Default)]
struct Trouble {
    many: u64,
    why: &'static str,
}

impl Relay {
    pub fn open(to: Through) -> Result<Self> {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut dice = [0; 32];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut dice)?;
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let relay = Self { port: door.local_addr()?.port(), secret: (hex(&dice[..16]), hex(&dice[16..])), trouble: Arc::default() };
        let (own, to) = (relay.clone(), Arc::new(to));
        std::thread::Builder::new().name("way to a proxy".into()).spawn(move || {
            for page in door.incoming().flatten() {
                let (own, to) = (own.clone(), to.clone());
                // Without a thread the connection closes, and the page is told that it didn't work.
                _ = std::thread::Builder::new().spawn(move || own.pass(page, &to));
            }
        })?;
        Ok(relay)
    }

    /// Its host with the secret in it, and its port.
    pub fn address(&self) -> (String, String) {
        (format!("{}:{}@127.0.0.1", self.secret.0, self.secret.1), self.port.to_string())
    }

    /// How often the proxy couldn't be used, and why the last time.
    pub fn trouble(&self) -> (u64, &'static str) {
        let t = self.trouble.lock().unwrap_or_else(PoisonError::into_inner);
        (t.many, t.why)
    }

    fn note(&self, why: &'static str) {
        let mut t = self.trouble.lock().unwrap_or_else(PoisonError::into_inner);
        *t = Trouble { many: t.many + 1, why };
    }

    fn pass(&self, mut page: TcpStream, to: &Through) -> Result<()> {
        page.set_read_timeout(Some(PATIENCE))?;
        let wanted = self.greet(&mut page)?;
        // What SOCKS has for "not allowed", "unreachable" and "failed".
        let answer = |code: u8| [5, code, 0, 1, 0, 0, 0, 0, 0, 0];
        let proxy = match reach(to) {
            Ok(mut proxy) => match connect(&mut proxy, to, &wanted) {
                Ok(200..=299) => proxy,
                Ok(said) => {
                    if said == 407 {
                        self.note("The proxy doesn't take this name and password.");
                    }
                    return page.write_all(&answer(match said {
                        403 | 407 => 2,
                        502..=504 => 4,
                        _ => 1,
                    }));
                }
                Err(_) => {
                    self.note("The proxy gives no answer that can be read.");
                    return page.write_all(&answer(1));
                }
            },
            Err(_) => {
                self.note("The proxy can't be reached.");
                return page.write_all(&answer(1));
            }
        };
        page.write_all(&answer(0))?;
        page.set_read_timeout(None)?;
        proxy.set_read_timeout(None)?;
        let (from_page, from_proxy) = (page.try_clone()?, proxy.try_clone()?);
        let back = std::thread::Builder::new().spawn(move || pour(from_proxy, page))?;
        pour(from_page, proxy);
        _ = back.join();
        Ok(())
    }

    /// Lets the web view in when it knows the secret, and gives the address it wants. (RFC 1928 and 1929.)
    fn greet(&self, page: &mut TcpStream) -> Result<String> {
        let no = |what: &str| Error::other(what.to_owned());
        let [version, many] = take(page)?;
        let mut ways = vec![0; many.into()];
        page.read_exact(&mut ways)?;
        if version != 5 || !ways.contains(&2) {
            page.write_all(&[5, 0xff])?;
            return Err(no("It comes without a password."));
        }
        page.write_all(&[5, 2])?;
        let [_, long] = take(page)?;
        let name = words(page, long)?;
        let [long] = take(page)?;
        let password = words(page, long)?;
        if (name, password) != self.secret {
            page.write_all(&[1, 1])?;
            return Err(no("It comes with another password."));
        }
        page.write_all(&[1, 0])?;
        let [_, what, _, kind] = take(page)?;
        let host = match kind {
            1 => Ipv4Addr::from(take::<4>(page)?).to_string(),
            3 => {
                let [long] = take(page)?;
                words(page, long)?
            }
            4 => format!("[{}]", Ipv6Addr::from(take::<16>(page)?)),
            _ => String::new(),
        };
        let port = u16::from_be_bytes(take(page)?);
        // A name must not add lines to what the proxy is asked.
        let fits = !host.is_empty() && host.bytes().all(|b| b.is_ascii_graphic() && !b"/@?#".contains(&b));
        if what != 1 || !fits {
            page.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0])?;
            return Err(no("It wants something else than a connection."));
        }
        Ok(format!("{host}:{port}"))
    }
}

fn take<const N: usize>(from: &mut TcpStream) -> Result<[u8; N]> {
    let mut out = [0; N];
    from.read_exact(&mut out)?;
    Ok(out)
}

fn words(from: &mut TcpStream, long: u8) -> Result<String> {
    let mut out = vec![0; long.into()];
    from.read_exact(&mut out)?;
    String::from_utf8(out).map_err(Error::other)
}

fn reach(to: &Through) -> Result<TcpStream> {
    let mut last = Error::other("It has no address.");
    for at in (to.host.trim_matches(['[', ']']), to.port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&at, PATIENCE) {
            Ok(proxy) => return Ok(proxy),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Asks the proxy for a connection, and gives the number it answers with.
fn connect(proxy: &mut TcpStream, to: &Through, wanted: &str) -> Result<u16> {
    let sign_in = to.sign_in.as_ref().map(|(n, p)| format!("Proxy-Authorization: Basic {}\r\n", base64(format!("{n}:{p}").as_bytes())));
    let asked = format!("CONNECT {wanted} HTTP/1.1\r\nHost: {wanted}\r\n{}\r\n", sign_in.unwrap_or_default());
    proxy.set_read_timeout(Some(PATIENCE))?;
    proxy.write_all(asked.as_bytes())?;
    // One by one, as what comes after the empty line is the page's.
    let mut said = Vec::new();
    while !said.ends_with(b"\r\n\r\n") {
        if said.len() > 65_536 {
            return Err(Error::other("It says too much."));
        }
        said.extend(take::<1>(proxy)?);
    }
    let said = String::from_utf8_lossy(&said);
    let number = said.strip_prefix("HTTP/1.").and_then(|s| s.split(' ').nth(1)).and_then(|n| n.trim().parse().ok());
    number.ok_or_else(|| Error::other("It is no HTTP proxy."))
}

/// Hands on what comes until it ends, and says so then. What breaks off closes both ways.
fn pour(mut from: TcpStream, mut to: TcpStream) {
    if std::io::copy(&mut from, &mut to).is_ok() {
        _ = to.shutdown(Shutdown::Write);
    } else {
        _ = to.shutdown(Shutdown::Both);
        _ = from.shutdown(Shutdown::Both);
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = (0..3).fold(0, |all, i| all << 8 | usize::from(three.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            out.push(if i <= three.len() { char::from(LETTERS[all >> (18 - 6 * i) & 63]) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A proxy that takes one password and then says back what it hears. Tells what it was asked for.
    fn proxy() -> (u16, Arc<Mutex<Vec<String>>>) {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (port, asked) = (door.local_addr().unwrap().port(), Arc::<Mutex<Vec<String>>>::default());
        let seen = asked.clone();
        std::thread::spawn(move || {
            for mut c in door.incoming().flatten() {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.extend(take::<1>(&mut c).unwrap());
                }
                let head = String::from_utf8(head).unwrap();
                let signed = head.contains("Proxy-Authorization: Basic YXBwOnA6c3Mgd29yZA==\r\n");
                seen.lock().unwrap().push(head.lines().next().unwrap().to_owned());
                // The page's own words may come with the answer.
                let answer = if signed { "HTTP/1.1 200 Fine\r\nVia: me\r\n\r\nhello " } else { "HTTP/1.1 407 No\r\n\r\n" };
                c.write_all(answer.as_bytes()).unwrap();
                if signed {
                    std::thread::spawn(move || pour(c.try_clone().unwrap(), c));
                }
            }
        });
        (port, asked)
    }

    /// Asks as a web view does. Gives how it was answered and what then came.
    fn ask(relay: &Relay, password: &str, address: &[u8]) -> Result<(u8, String)> {
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port))?;
        c.write_all(&[5, 2, 0, 2])?;
        assert_eq!(take::<2>(&mut c)?, [5, 2]);
        let name = &relay.secret.0;
        c.write_all(&[&[1, name.len() as u8], name.as_bytes(), &[password.len() as u8], password.as_bytes()].concat())?;
        if take::<2>(&mut c)? != [1, 0] {
            return Err(Error::other("refused"));
        }
        c.write_all(&[&[5, 1, 0], address, &80_u16.to_be_bytes()].concat())?;
        let code = take::<10>(&mut c)?[1];
        let mut rest = String::new();
        if code == 0 {
            c.write_all(b"world")?;
            c.shutdown(Shutdown::Write)?;
            c.read_to_string(&mut rest)?;
        }
        Ok((code, rest))
    }

    #[test]
    fn only_who_knows_the_secret_gets_to_the_proxy() {
        let (port, asked) = proxy();
        let relay = Relay::open(Through::new("127.0.0.1", port).sign_in("app", "p:ss word")).unwrap();
        let name = b"\x03\x09site.test";
        assert_eq!(ask(&relay, &relay.secret.1, name).unwrap(), (0, "hello world".into()));
        let own = [&[4_u8][..], &Ipv6Addr::LOCALHOST.octets()].concat();
        assert_eq!(ask(&relay, &relay.secret.1, &own).unwrap().0, 0);
        assert!(ask(&relay, "guessed", name).is_err());
        // One that offers no password isn't let in either.
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, relay.port)).unwrap();
        c.write_all(&[5, 1, 0]).unwrap();
        assert_eq!(take::<2>(&mut c).unwrap(), [5, 0xff]);
        // Nor does a name add to what is asked.
        assert_eq!(ask(&relay, &relay.secret.1, b"\x03\x06a\r\nb:c").unwrap().0, 7);
        assert_eq!(*asked.lock().unwrap(), ["CONNECT site.test:80 HTTP/1.1", "CONNECT [::1]:80 HTTP/1.1"]);
        assert_eq!(relay.trouble().0, 0);
    }

    #[test]
    fn a_proxy_that_says_no_lets_nothing_through_and_says_why() {
        let (port, _) = proxy();
        let relay = Relay::open(Through::new("127.0.0.1", port).sign_in("app", "another")).unwrap();
        assert_eq!(ask(&relay, &relay.secret.1, b"\x03\x09site.test").unwrap(), (2, String::new()));
        assert_eq!(relay.trouble(), (1, "The proxy doesn't take this name and password."));
        // A port that was free a moment ago.
        let gone = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let relay = Relay::open(Through::new("127.0.0.1", gone)).unwrap();
        assert_eq!(ask(&relay, &relay.secret.1, b"\x03\x09site.test").unwrap().0, 1);
        assert_eq!(relay.trouble(), (1, "The proxy can't be reached."));
    }

    #[test]
    fn letters_for_bytes() {
        assert_eq!(
            ["", "a", "ab", "abc", "app:p:ss word"].map(|t| base64(t.as_bytes())),
            ["", "YQ==", "YWI=", "YWJj", "YXBwOnA6c3Mgd29yZA=="]
        );
    }
}
