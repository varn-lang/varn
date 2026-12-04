use std::io::{BufRead, Write};

use serde_json::Value;

use crate::protocol::{Event, Request, Response};

#[derive(Default)]
pub struct Channel {
    seq: i64,
}

impl Channel {
    pub fn read(&mut self) -> Option<Request> {
        let mut input = std::io::stdin().lock();
        loop {
            let raw = read_message(&mut input)?;
            if let Ok(request) = serde_json::from_str(&raw) {
                return Some(request);
            }
        }
    }

    pub fn respond(&mut self, request: &Request, result: Result<Option<Value>, String>) {
        let (success, message, body) = match result {
            Ok(body) => (true, None, body),
            Err(message) => (false, Some(message), None),
        };
        self.seq += 1;
        write_message(&Response {
            seq: self.seq,
            r#type: "response",
            request_seq: request.seq,
            success,
            command: request.command.clone(),
            message,
            body,
        });
    }

    pub fn event(&mut self, event: &'static str, body: Option<Value>) {
        self.seq += 1;
        write_message(&Event::new(self.seq, event, body));
    }
}

fn read_message(input: &mut impl BufRead) -> Option<String> {
    let mut len: usize = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some(rest) = line.strip_prefix("Content-Length:") {
            len = rest.trim().parse().ok()?;
        }
    }
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    input.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn write_message(message: &impl serde::Serialize) {
    let Ok(text) = serde_json::to_string(message) else {
        return;
    };
    let mut handle = std::io::stdout().lock();
    let _ = write!(handle, "Content-Length: {}\r\n\r\n{text}", text.len());
    let _ = handle.flush();
}
