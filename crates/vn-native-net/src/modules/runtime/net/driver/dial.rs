use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const NEXT_ATTEMPT_AFTER: Duration = Duration::from_millis(250);

pub(super) fn first_to_answer(
    addrs: Vec<SocketAddr>,
    timeout: Duration,
) -> Result<TcpStream, String> {
    let mut waiting = alternate_families(addrs).into_iter();
    let (report, outcomes) = mpsc::channel();
    let mut running = 0usize;
    let mut last = String::new();
    loop {
        if let Some(addr) = waiting.next() {
            let report = report.clone();
            let attempt = std::thread::Builder::new()
                .name("vn-dial".to_owned())
                .spawn(move || {
                    let outcome = TcpStream::connect_timeout(&addr, timeout)
                        .map_err(|e| format!("{addr}: {e}"));
                    let _ = report.send(outcome);
                });
            match attempt {
                Ok(_) => running += 1,
                Err(e) => last = format!("{addr}: {e}"),
            }
        }
        if running == 0 {
            if waiting.len() == 0 {
                return Err(last);
            }
            continue;
        }
        match outcomes.recv_timeout(NEXT_ATTEMPT_AFTER) {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(failure)) => {
                running -= 1;
                last = failure;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(last),
        }
    }
}

fn alternate_families(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let total = addrs.len();
    let leading_is_v4 = addrs.first().is_some_and(SocketAddr::is_ipv4);
    let (leading, trailing): (Vec<_>, Vec<_>) = addrs
        .into_iter()
        .partition(|addr| addr.is_ipv4() == leading_is_v4);
    let mut leading = leading.into_iter();
    let mut trailing = trailing.into_iter();
    let mut ordered = Vec::with_capacity(total);
    while ordered.len() < total {
        ordered.extend(leading.next());
        ordered.extend(trailing.next());
    }
    ordered
}
