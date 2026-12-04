use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

use serde_json::Value;

use crate::protocol::{Event, Request, Response};

pub struct Channel {
    input: BufReader<TcpStream>,
    output: TcpStream,
    seq: i64,
}

impl Channel {
    pub fn connect(address: &str) -> std::io::Result<Self> {
        let output = TcpStream::connect(address)?;
        output.set_nodelay(true)?;
        let input = BufReader::new(output.try_clone()?);
        Ok(Self {
            input,
            output,
            seq: 0,
        })
    }

    pub fn read(&mut self) -> Option<Request> {
        loop {
            let raw = read_message(&mut self.input)?;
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
        let response = Response {
            seq: self.seq,
            r#type: "response",
            request_seq: request.seq,
            success,
            command: request.command.clone(),
            message,
            body,
        };
        self.write(&response);
    }

    pub fn event(&mut self, event: &'static str, body: Option<Value>) {
        self.seq += 1;
        let event = Event::new(self.seq, event, body);
        self.write(&event);
    }

    fn write(&mut self, message: &impl serde::Serialize) {
        let Ok(text) = serde_json::to_string(message) else {
            return;
        };
        let framed = format!("Content-Length: {}\r\n\r\n{text}", text.len());
        let _ = self.output.write_all(framed.as_bytes());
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
