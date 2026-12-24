use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::convert::Infallible;

/// About 3 ms of work, for `mixed.py`.
fn calculate() -> u64 {
    let mut x = 88172645463325252u64;
    for _ in 0..1500000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
    }
    x >> 1
}

async fn answer(request: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    if request.uri().path() == "/slow" {
        return Ok(Response::new(Full::new(Bytes::from(calculate().to_string()))));
    }
    let (status, text) = if request.uri().path() == "/hello" { (StatusCode::OK, "Hello, World!") } else { (StatusCode::NOT_FOUND, "Not found") };
    let mut response = Response::new(Full::new(Bytes::from_static(text.as_bytes())));
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    Ok(response)
}

/// One thread, like the other servers, unless `WORKERS` says how many.
fn main() {
    let mut runtime = match std::env::var("WORKERS") {
        Ok(workers) => {
            let mut several = tokio::runtime::Builder::new_multi_thread();
            several.worker_threads(workers.parse().unwrap());
            several
        }
        Err(_) => tokio::runtime::Builder::new_current_thread(),
    };
    runtime.enable_io().build().unwrap().block_on(serve());
}

async fn serve() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8103").await.unwrap();
    loop {
        let (stream, _) = listener.accept().await.unwrap();
        stream.set_nodelay(true).unwrap();
        tokio::spawn(hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), service_fn(answer)));
    }
}
