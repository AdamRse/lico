//! `Client`: one SFTP conversation over a pair of byte streams (ssh's standard input and
//! output): folders, renames, and whole files with many blocks asked ahead (a NAS answers each
//! one only after a network round trip). Must not know about ssh nor which files to copy.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::SystemTime;

use super::proto::{Attrs, Body, Reader, ask, open, reply, status};

/// Bytes per block: the most every server accepts.
const BLOCK: usize = 32 * 1024;
/// Blocks asked before waiting for the first answer.
const AHEAD: usize = 64;
/// Bytes that may be missing before the end of an interrupted file: blocks sent together.
pub const WINDOW: u64 = (BLOCK * AHEAD) as u64;
/// Largest answer accepted.
const MAX_PACKET: usize = 1 << 20;
/// Replaces the target in one go, unlike SFTP's own rename.
const POSIX_RENAME: &str = "posix-rename@openssh.com";

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub enum SftpError {
    /// The conversation is over (connection lost, or refused from the start).
    #[error("connection closed: {0}")]
    Closed(io::Error),
    /// The NAS answered no.
    #[error("{message} (code {code})")]
    Refused { code: u32, message: String },
    /// A file of this PC failed.
    #[error("{0}")]
    Local(io::Error),
}

impl SftpError {
    /// Whether the file or folder does not exist.
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Refused { code, .. } if *code == status::NO_SUCH_FILE)
    }
}

pub type SftpResult<T> = Result<T, SftpError>;

/// An open file or folder of the NAS.
pub struct Handle(Vec<u8>);

/// One SFTP conversation.
pub struct Client {
    input: Box<dyn Write + Send>,
    output: Box<dyn Read + Send>,
    next_id: u32,
    posix_rename: bool,
}

fn garbled() -> SftpError {
    SftpError::Closed(io::Error::new(
        io::ErrorKind::InvalidData,
        "unexpected answer",
    ))
}

/// The refusal in a `STATUS` answer; `None` when it says all is well.
fn refusal(body: &[u8]) -> Option<SftpError> {
    let mut reader = Reader(body);
    let code = reader.u32().unwrap_or(u32::MAX);
    let message = reader.text().unwrap_or_default();
    (code != status::OK).then_some(SftpError::Refused { code, message })
}

impl Client {
    /// Starts the conversation: `input` goes to the NAS, `output` comes from it.
    pub fn start(input: Box<dyn Write + Send>, output: Box<dyn Read + Send>) -> SftpResult<Self> {
        let mut client = Self {
            input,
            output,
            next_id: 0,
            posix_rename: false,
        };
        client.write(ask::INIT, &3u32.to_be_bytes(), &[])?;
        let (kind, body) = client.read()?;
        if kind != reply::VERSION {
            return Err(garbled());
        }
        let mut reader = Reader(&body);
        reader.u32().ok_or_else(garbled)?;
        while let (Some(name), Some(_)) = (reader.text(), reader.bytes()) {
            client.posix_rename |= name == POSIX_RENAME;
        }
        Ok(client)
    }

    fn write(&mut self, kind: u8, head: &[u8], body: &[u8]) -> SftpResult<()> {
        let len = u32::try_from(1 + head.len() + body.len()).map_err(|_| garbled())?;
        let mut packet = Vec::with_capacity(5 + head.len() + body.len());
        packet.extend(len.to_be_bytes());
        packet.push(kind);
        packet.extend(head);
        packet.extend(body);
        self.input
            .write_all(&packet)
            .and_then(|()| self.input.flush())
            .map_err(SftpError::Closed)
    }

    fn read(&mut self) -> SftpResult<(u8, Vec<u8>)> {
        let mut head = [0; 5];
        self.output
            .read_exact(&mut head)
            .map_err(SftpError::Closed)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if !(1..=MAX_PACKET).contains(&len) {
            return Err(garbled());
        }
        let mut body = vec![0; len - 1];
        self.output
            .read_exact(&mut body)
            .map_err(SftpError::Closed)?;
        Ok((head[4], body))
    }

    /// Sends a request and gives its number back.
    fn send(&mut self, kind: u8, body: &Body) -> SftpResult<u32> {
        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        self.write(kind, &id.to_be_bytes(), &body.0)?;
        Ok(id)
    }

    /// The next answer: its request, kind and content.
    fn receive(&mut self) -> SftpResult<(u32, u8, Vec<u8>)> {
        let (kind, mut body) = self.read()?;
        let id = Reader(&body).u32().ok_or_else(garbled)?;
        body.drain(..4);
        Ok((id, kind, body))
    }

    /// Sends a request and waits for its answer, which must be of kind `wanted`.
    fn call(&mut self, kind: u8, body: &Body, wanted: u8) -> SftpResult<Vec<u8>> {
        let id = self.send(kind, body)?;
        let (answer, kind, body) = self.receive()?;
        if answer != id {
            return Err(garbled());
        }
        if kind == reply::STATUS
            && let Some(err) = refusal(&body)
        {
            return Err(err);
        }
        if kind == wanted {
            Ok(body)
        } else {
            Err(garbled())
        }
    }

    fn order(&mut self, kind: u8, body: &Body) -> SftpResult<()> {
        self.call(kind, body, reply::STATUS).map(|_| ())
    }

    fn handle(&mut self, kind: u8, body: &Body) -> SftpResult<Handle> {
        let answer = self.call(kind, body, reply::HANDLE)?;
        let handle = Reader(&answer).bytes().ok_or_else(garbled)?;
        Ok(Handle(handle.to_vec()))
    }

    /// Opens a file to read it.
    pub fn open_read(&mut self, path: &Path) -> SftpResult<Handle> {
        let body = Body::default().path(path).u32(open::READ);
        self.handle(ask::OPEN, &body.attrs(None, None))
    }

    /// Opens a file to write it, created if missing, never emptied.
    pub fn open_write(&mut self, path: &Path) -> SftpResult<Handle> {
        let body = Body::default().path(path).u32(open::WRITE | open::CREATE);
        self.handle(ask::OPEN, &body.attrs(None, None))
    }

    pub fn close(&mut self, handle: Handle) -> SftpResult<()> {
        self.order(ask::CLOSE, &Body::default().bytes(&handle.0))
    }

    /// Sets the rights and date of an open file.
    pub fn set_attrs(
        &mut self,
        handle: &Handle,
        mode: Option<u32>,
        modified: SystemTime,
    ) -> SftpResult<()> {
        let body = Body::default().bytes(&handle.0);
        self.order(ask::FSETSTAT, &body.attrs(mode, Some(modified)))
    }

    /// What a path is, links followed.
    pub fn stat(&mut self, path: &Path) -> SftpResult<Attrs> {
        let answer = self.call(ask::STAT, &Body::default().path(path), reply::ATTRS)?;
        Reader(&answer).attrs().ok_or_else(garbled)
    }

    /// Content of a folder (`.` and `..` left out).
    pub fn read_dir(&mut self, path: &Path) -> SftpResult<Vec<(OsString, Attrs)>> {
        let handle = self.handle(ask::OPENDIR, &Body::default().path(path))?;
        let body = Body::default().bytes(&handle.0);
        let mut found = Vec::new();
        let end = loop {
            match self.call(ask::READDIR, &body, reply::NAME) {
                Ok(answer) => found.extend(Reader(&answer).names().ok_or_else(garbled)?),
                Err(SftpError::Refused { code, .. }) if code == status::EOF => break Ok(found),
                Err(err) => break Err(err),
            }
        };
        self.close(handle)?;
        end
    }

    pub fn make_dir(&mut self, path: &Path) -> SftpResult<()> {
        self.order(ask::MKDIR, &Body::default().path(path).attrs(None, None))
    }

    /// Removes an empty folder.
    pub fn remove_dir(&mut self, path: &Path) -> SftpResult<()> {
        self.order(ask::RMDIR, &Body::default().path(path))
    }

    pub fn remove(&mut self, path: &Path) -> SftpResult<()> {
        self.order(ask::REMOVE, &Body::default().path(path))
    }

    /// Renames a file, replacing `to`.
    pub fn rename(&mut self, from: &Path, to: &Path) -> SftpResult<()> {
        if self.posix_rename {
            let body = Body::default().bytes(POSIX_RENAME.as_bytes());
            return self.order(ask::EXTENDED, &body.path(from).path(to));
        }
        match self.remove(to) {
            Err(err) if !err.is_missing() => return Err(err),
            _ => {}
        }
        self.order(ask::RENAME, &Body::default().path(from).path(to))
    }

    /// Reads an open file from `start` to `size` into `file`; `progress` gets the bytes done.
    pub fn download(
        &mut self,
        handle: &Handle,
        file: &File,
        start: u64,
        size: u64,
        progress: &mut dyn FnMut(u64),
    ) -> SftpResult<()> {
        let mut asked: HashMap<u32, (u64, u32)> = HashMap::new();
        let (mut next, mut done) = (start, start);
        while done < size {
            while next < size && asked.len() < AHEAD {
                let len = u32::try_from((size - next).min(BLOCK as u64)).unwrap_or(0);
                let id = self.ask_block(handle, next, len)?;
                asked.insert(id, (next, len));
                next += u64::from(len);
            }
            let (id, kind, body) = self.receive()?;
            let (offset, len) = asked.remove(&id).ok_or_else(garbled)?;
            if kind != reply::DATA {
                self.drain(asked.len())?;
                // The end came too soon: the file changed meanwhile.
                return Err(refusal(&body).unwrap_or_else(garbled));
            }
            let data = Reader(&body).bytes().ok_or_else(garbled)?;
            let got = u32::try_from(data.len()).unwrap_or(u32::MAX);
            if got == 0 || got > len {
                return Err(garbled());
            }
            if let Err(err) = file.write_all_at(data, offset) {
                self.drain(asked.len())?;
                return Err(SftpError::Local(err));
            }
            // A server may give less than asked.
            if got < len {
                let rest = (offset + u64::from(got), len - got);
                let id = self.ask_block(handle, rest.0, rest.1)?;
                asked.insert(id, rest);
            }
            done += u64::from(got);
            progress(done);
        }
        Ok(())
    }

    fn ask_block(&mut self, handle: &Handle, offset: u64, len: u32) -> SftpResult<u32> {
        let body = Body::default().bytes(&handle.0).u64(offset).u32(len);
        self.send(ask::READ, &body)
    }

    /// Reads `count` answers nobody needs any more, so the conversation can go on.
    fn drain(&mut self, count: usize) -> SftpResult<()> {
        for _ in 0..count {
            self.receive()?;
        }
        Ok(())
    }

    /// Writes `file` from `start` to `size` into an open file; `progress` gets the bytes done.
    pub fn upload(
        &mut self,
        handle: &Handle,
        file: &File,
        start: u64,
        size: u64,
        progress: &mut dyn FnMut(u64),
    ) -> SftpResult<()> {
        let mut sent: HashMap<u32, u64> = HashMap::new();
        let (mut next, mut done) = (start, start);
        let mut block = vec![0; BLOCK];
        while done < size {
            while next < size && sent.len() < AHEAD {
                let len = (size - next).min(BLOCK as u64);
                let part = &mut block[..len as usize];
                if let Err(err) = file.read_exact_at(part, next) {
                    self.drain(sent.len())?;
                    return Err(SftpError::Local(err));
                }
                let body = Body::default().bytes(&handle.0).u64(next).bytes(part);
                sent.insert(self.send(ask::WRITE, &body)?, len);
                next += len;
            }
            let (id, kind, body) = self.receive()?;
            let len = sent.remove(&id).ok_or_else(garbled)?;
            if kind != reply::STATUS {
                return Err(garbled());
            }
            if let Some(err) = refusal(&body) {
                self.drain(sent.len())?;
                return Err(err);
            }
            done += len;
            progress(done);
        }
        Ok(())
    }
}
