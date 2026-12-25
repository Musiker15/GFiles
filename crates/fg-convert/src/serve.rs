//! A page of this PC as Edge gets it to print: from a server on this PC, for as long as the printing takes. A page that
//! is opened as a file may show other files, also those of other PCs, to which Windows would then sign in. One from a
//! server can't, and this one gives out only the page, and the pictures, styles and fonts beside it.

use crate::ending;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What a page may take in, by its ending, and what that is.
const KINDS: [(&str, &str); 17] = [
    ("css", "text/css"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("jfif", "image/jpeg"),
    ("gif", "image/gif"),
    ("svg", "image/svg+xml"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
];

/// A page on its server.
pub(crate) struct Served {
    listener: TcpListener,
    page: PathBuf,
    folder: PathBuf,
    /// A word that whoever asks must know: other programs on this PC could ask too.
    word: String,
}

impl Served {
    /// A server for the page at `page`.
    ///
    /// # Errors
    ///
    /// When Windows gives no port.
    pub(crate) fn new(page: &Path) -> io::Result<Self> {
        use std::hash::{BuildHasher, RandomState};
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        // Each state is made of random numbers.
        let word = format!(
            "{:016x}{:016x}",
            RandomState::new().hash_one(1),
            RandomState::new().hash_one(2)
        );
        Ok(Self {
            listener,
            page: page.to_path_buf(),
            folder: page.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
            word,
        })
    }

    /// The page's address.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say which port it is.
    pub(crate) fn address(&self) -> io::Result<String> {
        Ok(format!(
            "http://127.0.0.1:{}/{}/",
            self.listener.local_addr()?.port(),
            self.word
        ))
    }

    /// Answers until `done` is set.
    pub(crate) fn answer(&self, done: &AtomicBool) {
        std::thread::scope(|scope| {
            while !done.load(Ordering::SeqCst) {
                match self.listener.accept() {
                    Ok((stream, _)) => {
                        scope.spawn(move || self.one(&stream));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
    }

    fn one(&self, mut stream: &TcpStream) {
        let wait = Some(Duration::from_secs(2));
        let ready = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_read_timeout(wait));
        if ready.and_then(|()| stream.set_write_timeout(wait)).is_err() {
            return;
        }
        let mut line = String::new();
        let mut asked = BufReader::new(stream.take(16 << 10));
        if asked.read_line(&mut line).is_err() {
            return;
        }
        // The rest of the question is read, or Windows would break off the answer.
        let mut rest = String::new();
        while asked.read_line(&mut rest).is_ok_and(|read| read > 2) {
            rest.clear();
        }
        let file = line
            .strip_prefix("GET ")
            .and_then(|rest| rest.split(' ').next())
            .and_then(|way| self.file(way));
        let found = file.and_then(|(path, kind)| Some((fs::read(path).ok()?, kind)));
        let (status, (body, kind)) = match found {
            Some(found) => ("200 OK", found),
            None => ("404 Not Found", (Vec::new(), "text/plain")),
        };
        let mut head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        let _ = write!(head, "Content-Type: {kind}\r\nX-Content-Type-Options: nosniff\r\n");
        head.push_str(
            "Content-Security-Policy: default-src 'none'; img-src 'self' data:; font-src 'self' data:; \
             style-src 'self' 'unsafe-inline'; form-action 'none'; base-uri 'none'; sandbox allow-same-origin\r\n\r\n",
        );
        let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
    }

    /// The file for an address, and what it is. None for what isn't given out.
    fn file(&self, way: &str) -> Option<(PathBuf, &'static str)> {
        let rest = way.strip_prefix('/')?.strip_prefix(&self.word)?.strip_prefix('/')?;
        let rest = rest.split(['?', '#']).next()?;
        if rest.is_empty() {
            return Some((self.page.clone(), "text/html"));
        }
        let rest = PathBuf::from(decoded(rest)?);
        // Only names: no way up, no drive and no other PC. A colon would name a stream.
        let inside = rest.components().all(|part| match part {
            Component::Normal(name) => !name.as_encoded_bytes().contains(&b':'),
            Component::CurDir => true,
            _ => false,
        });
        let ext = ending(&rest);
        let kind = KINDS.iter().find(|(own, _)| *own == ext)?.1;
        let path = self.folder.join(rest);
        // A link could lead anywhere.
        let real = fs::canonicalize(&path).ok()?;
        (inside && real.starts_with(fs::canonicalize(&self.folder).ok()?)).then_some((path, kind))
    }
}

/// `text` with the letters its `%20` and the like stand for.
fn decoded(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let two = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_and_what_belongs_to_it_are_given_out() {
        let around = std::env::temp_dir().join(format!("fg-convert serve {}", std::process::id()));
        let folder = around.join("own");
        fs::create_dir_all(folder.join("pictures ä")).expect("a folder");
        for name in [
            "own/page.html",
            "own/other.html",
            "own/secret.txt",
            "own/pictures ä/a.png",
            "out.png",
        ] {
            fs::write(around.join(name), name).expect("a file");
        }
        let served = Served::new(&folder.join("page.html")).expect("a server");
        let word = served.word.clone();
        let ask = |way: &str| served.file(way).map(|(_, kind)| kind);
        let own = |rest: &str| ask(&format!("/{word}/{rest}"));
        assert_eq!(own(""), Some("text/html"));
        assert_eq!(own("pictures%20%C3%A4/a.png?v=1"), Some("image/png"));
        for no in [
            "secret.txt",
            "other.html",
            "../out.png",
            "%2e%2e/out.png",
            "..%5cout.png",
            "C:/x.png",
            "//nas/x.png",
            "%5c%5cnas%5cx.png",
        ] {
            assert_eq!(own(no), None, "{no}");
        }
        assert_eq!(ask("/"), None);
        assert_eq!(ask("/pictures%20%C3%A4/a.png"), None);
        fs::remove_dir_all(&around).expect("it goes");
    }
}
