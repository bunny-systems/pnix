use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

pub(crate) const UPLOADED: &str = "Fri, 01 Jan 2027 16:29:57 GMT";

pub(crate) struct TestServer {
    address: SocketAddr,
}

impl TestServer {
    pub(crate) fn new(redirects: &'static [(&str, &str)]) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                answer(&stream.unwrap(), redirects);
            }
        });
        TestServer { address }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }
}

fn answer(mut stream: &TcpStream, redirects: &[(&str, &str)]) {
    let request: Vec<String> = BufReader::new(stream)
        .lines()
        .map(Result::unwrap)
        .take_while(|line| !line.is_empty())
        .collect();
    let path = request[0].split(' ').nth(1).unwrap();
    let answer = match redirects.iter().find(|(from, _)| *from == path) {
        Some((_, to)) => format!("302 Found\r\nLocation: {to}"),
        None => format!("200 OK\r\nLast-Modified: {UPLOADED}"),
    };
    write!(
        stream,
        "HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
}
