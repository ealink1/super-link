//! A bounded, ordered TCP relay. Delay is per flight, not per read syscall.
//! The jitter profile adds periodic stalls without corrupting the SSH stream.
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{
    TcpListener, TcpStream,
    tcp::{OwnedReadHalf, OwnedWriteHalf},
};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until};

pub struct Link {
    pub port: u16,
    pub cut: watch::Sender<u32>,
    _runtime: tokio::runtime::Runtime,
}

impl Link {
    pub fn start(target: u16, delay_ms: u64, jitter: bool) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let listener = rt.block_on(TcpListener::bind(("127.0.0.1", 0))).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (cut, _) = watch::channel(0);
        let current = cut.clone();
        rt.spawn(async move {
            while let Ok((downstream, _)) = listener.accept().await {
                let mut disconnected = current.subscribe();
                tokio::spawn(async move {
                    let Ok(upstream) = TcpStream::connect(("127.0.0.1", target)).await else {
                        return;
                    };
                    downstream.set_nodelay(true).unwrap();
                    upstream.set_nodelay(true).unwrap();
                    let (a, b) = downstream.into_split();
                    let (c, d) = upstream.into_split();
                    tokio::select! {
                        _=disconnected.changed()=>{},
                        _=pipe(a,d,delay_ms,jitter)=>{},
                        _=pipe(c,b,delay_ms,jitter)=>{},
                    }
                });
            }
        });
        Self {
            port,
            cut,
            _runtime: rt,
        }
    }
}

async fn pipe(mut input: OwnedReadHalf, mut output: OwnedWriteHalf, delay: u64, jitter: bool) {
    let (tx, mut rx) = mpsc::channel::<(Instant, Vec<u8>)>(64);
    let receive = async move {
        let mut buffer = vec![0; 64 << 10];
        let mut count = 0;
        while let Ok(n) = input.read(&mut buffer).await {
            if n == 0 {
                break;
            }
            count += 1;
            let extra = if jitter && count % 31 == 0 { 45 } else { 0 };
            let due = Instant::now() + Duration::from_millis(delay + extra);
            if tx.send((due, buffer[..n].to_vec())).await.is_err() {
                break;
            }
        }
    };
    let send = async move {
        while let Some((due, data)) = rx.recv().await {
            sleep_until(due).await;
            if output.write_all(&data).await.is_err() {
                break;
            }
        }
    };
    tokio::select! {_=receive=>{},_=send=>{}}
}
