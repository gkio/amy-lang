//! `client URL REQUESTS TASKS CERT`: the same as the others, with reqwest, which uses hyper.
#[tokio::main]
async fn main() {
    // Otherwise it takes ring. Amy uses this one.
    rustls::crypto::aws_lc_rs::default_provider().install_default().unwrap();
    let args: Vec<String> = std::env::args().collect();
    let (requests, tasks): (usize, usize) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let trusted = reqwest::Certificate::from_pem(&std::fs::read(&args[4]).unwrap()).unwrap();
    let client = reqwest::Client::builder().add_root_certificate(trusted).http1_only().pool_max_idle_per_host(256).build().unwrap();
    let work: Vec<_> = (0..tasks)
        .map(|_| {
            let (client, url) = (client.clone(), args[1].clone());
            tokio::spawn(async move {
                let mut sum = 0;
                for _ in 0..requests / tasks {
                    let mut answer = client.get(&url).send().await.unwrap();
                    while let Some(piece) = answer.chunk().await.unwrap() {
                        sum += piece.len();
                    }
                }
                sum
            })
        })
        .collect();
    let mut sum = 0;
    for one in work {
        sum += one.await.unwrap();
    }
    println!("{sum}");
}
