//! The same as `light.amy`, with Tokio.
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{channel, Sender};
use tokio::task::JoinHandle;

async fn sum_of(tasks: Vec<JoinHandle<i64>>) -> i64 {
    let mut sum = 0;
    for task in tasks {
        sum += task.await.unwrap();
    }
    sum
}

async fn start(n: i64) -> i64 {
    sum_of((0..n).map(|i| tokio::spawn(async move { i })).collect()).await
}

fn compute(until: Instant) {
    while Instant::now() < until {}
}

async fn ping(n: i64, begin: Instant) -> i64 {
    let ((there, mut balls), (back, mut answers)) = (channel(1), channel(1));
    tokio::spawn(async move {
        compute(begin);
        while let Some(ball) = balls.recv().await {
            back.send(ball).await.unwrap();
        }
    });
    let sum = tokio::spawn(async move {
        compute(begin);
        let mut sum = 0;
        for i in 0..n {
            there.send(i).await.unwrap();
            sum += answers.recv().await.unwrap();
        }
        sum
    });
    sum.await.unwrap()
}

async fn many(n: i64) -> i64 {
    let (out, mut numbers) = channel(128);
    for from in 0..8 {
        let out = out.clone();
        tokio::spawn(async move {
            for i in (from..n).step_by(8) {
                out.send(i).await.unwrap();
            }
        });
    }
    drop(out);
    let sum = tokio::spawn(async move {
        let mut sum = 0;
        while let Some(number) = numbers.recv().await {
            sum += number;
        }
        sum
    });
    sum.await.unwrap()
}

fn skynet(out: Sender<i64>, number: i64, size: i64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        if size == 1 {
            out.send(number).await.unwrap();
            return;
        }
        let (sender, mut sums) = channel(10);
        for i in 0..10 {
            tokio::spawn(skynet(sender.clone(), number + i * (size / 10), size / 10));
        }
        let mut sum = 0;
        for _ in 0..10 {
            sum += sums.recv().await.unwrap();
        }
        out.send(sum).await.unwrap();
    })
}

async fn run_skynet(n: i64) -> i64 {
    let (out, mut sum) = channel(1);
    tokio::spawn(skynet(out, 0, n));
    sum.recv().await.unwrap()
}

async fn wait(n: i64) -> i64 {
    let one = |i| async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        i
    };
    sum_of((0..n).map(|i| tokio::spawn(one(i))).collect()).await
}

async fn echo(mut socket: TcpStream) {
    let mut text = vec![0; 16384];
    while let Ok(count @ 1..) = socket.read(&mut text).await {
        socket.write_all(&text[..count]).await.unwrap();
    }
}

async fn ask(address: std::net::SocketAddr, rounds: i64) -> i64 {
    let mut socket = TcpStream::connect(address).await.unwrap();
    socket.set_nodelay(true).unwrap();
    let (said, mut heard, mut bytes) = ([b'x'; 64], vec![0; 16384], 0);
    for _ in 0..rounds {
        socket.write_all(&said).await.unwrap();
        let mut got = 0;
        while got < 64 {
            got += socket.read(&mut heard).await.unwrap();
        }
        bytes += got as i64;
    }
    bytes
}

async fn connections(n: i64) -> i64 {
    let ear = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = ear.local_addr().unwrap();
    let clients = (0..64).map(|_| tokio::spawn(ask(address, n / 64))).collect();
    for _ in 0..64 {
        let (socket, _) = ear.accept().await.unwrap();
        socket.set_nodelay(true).unwrap();
        tokio::spawn(echo(socket));
    }
    sum_of(clients).await
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n = args[2].parse().unwrap();
    let begin = Instant::now();
    let threads = std::env::var("AMY_WORKERS").map_or(1, |n| n.parse().unwrap());
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(threads).enable_all().build().unwrap();
    let result = runtime.block_on(async {
        match &*args[1] {
            "start" => start(n).await,
            "ping" => ping(n, begin).await,
            "apart" => ping(n, begin + Duration::from_millis(20)).await,
            "many" => many(n).await,
            "skynet" => run_skynet(n).await,
            "wait" => wait(n).await,
            _ => connections(n).await,
        }
    });
    // What the tasks of `apart` do before they begin is not part of it.
    let before = if args[1] == "apart" { Duration::from_millis(20) } else { Duration::ZERO };
    println!("{result} {}", (begin.elapsed() - before).as_nanos());
}
