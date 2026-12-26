use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};

use futures_util::{stream, StreamExt};
use mc_launcher_core::{
    net::download::{Checksum, DownloadTask},
    progress::{ProgressEvent, ProgressReporter, SkipReason},
};
use reqwest::Client;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncWriteExt, BufWriter};

pub(super) const WORKERS: usize = 24;
const BUFFER_BYTES: usize = 256 * 1024;
pub(super) type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Transfer {
    pub task: DownloadTask,
    pub size: Option<u64>,
}

impl From<DownloadTask> for Transfer {
    fn from(task: DownloadTask) -> Self {
        Self { task, size: None }
    }
}

pub(super) fn client() -> Result<Client, Error> {
    static SHARED: OnceLock<Client> = OnceLock::new();
    if let Some(client) = SHARED.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .user_agent(concat!(
            "Solace-Launcher/",
            env!("CARGO_PKG_VERSION"),
            " (com.launcher.solaceclient)"
        ))
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .pool_max_idle_per_host(WORKERS)
        .pool_idle_timeout(Duration::from_secs(90))
        .http2_keep_alive_interval(Duration::from_secs(25))
        .http2_keep_alive_timeout(Duration::from_secs(10))
        .build()?;
    let shared = SHARED.get_or_init(|| client);
    Ok(shared.clone())
}

fn cache_matches(transfer: &Transfer) -> Result<bool, Error> {
    let path = &transfer.task.destination;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(io::Error::other(format!(
            "{} is not a regular download file.",
            path.display()
        ))
        .into());
    }
    if transfer.size.is_some_and(|size| size != metadata.len()) {
        return Ok(false);
    }
    Ok(match &transfer.task.checksum {
        Some(Checksum::Sha1(expected)) => {
            let mut hash = Sha1::new();
            io::copy(&mut File::open(path)?, &mut hash)?;
            format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected)
        }
        Some(Checksum::Sha256(expected)) => {
            let mut hash = Sha256::new();
            io::copy(&mut File::open(path)?, &mut hash)?;
            format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected)
        }
        None if transfer.size.is_some() => true,
        None => valid_library(path, metadata.len()),
    })
}

fn valid_library(path: &Path, length: u64) -> bool {
    length > 0
        && File::open(path)
            .ok()
            .and_then(|file| zip::ZipArchive::new(file).ok())
            .is_some_and(|archive| !archive.is_empty())
}

async fn transfer(client: &Client, item: &Transfer) -> Result<bool, Error> {
    let task = &item.task;
    let cached = item.clone();
    if tokio::task::spawn_blocking(move || cache_matches(&cached)).await?? {
        return Ok(false);
    }
    let parent = task
        .destination
        .parent()
        .ok_or("The download has no parent directory.")?;
    tokio::fs::create_dir_all(parent).await?;
    let temp = tempfile::Builder::new()
        .prefix(".solace-download-")
        .tempfile_in(parent)?;
    let mut response = client.get(&task.url).send().await?.error_for_status()?;
    let length = item.size.or_else(|| response.content_length());
    let mut writer =
        BufWriter::with_capacity(BUFFER_BYTES, tokio::fs::File::from_std(temp.reopen()?));
    let mut sha1 = matches!(task.checksum, Some(Checksum::Sha1(_))).then(Sha1::new);
    let mut sha256 = matches!(task.checksum, Some(Checksum::Sha256(_))).then(Sha256::new);
    let mut received = 0u64;
    while let Some(chunk) = response.chunk().await? {
        received += chunk.len() as u64;
        if length.is_some_and(|expected| received > expected) {
            return Err(io::Error::other("Download exceeded its advertised size.").into());
        }
        if let Some(hash) = &mut sha1 {
            hash.update(&chunk);
        }
        if let Some(hash) = &mut sha256 {
            hash.update(&chunk);
        }
        writer.write_all(&chunk).await?;
    }
    writer.flush().await?;
    drop(writer);
    let matches = match &task.checksum {
        Some(Checksum::Sha1(expected)) => {
            format!("{:x}", sha1.unwrap().finalize()).eq_ignore_ascii_case(expected)
        }
        Some(Checksum::Sha256(expected)) => {
            format!("{:x}", sha256.unwrap().finalize()).eq_ignore_ascii_case(expected)
        }
        None if item.size.is_some() => true,
        None => valid_library(temp.path(), received),
    };
    if !matches || length.is_some_and(|expected| expected != received) {
        return Err(io::Error::other("Downloaded file failed its integrity check.").into());
    }
    temp.persist(&task.destination)
        .map_err(|failure| failure.error)?;
    Ok(true)
}

async fn run(
    client: &Client,
    transfers: Vec<Transfer>,
    reporter: &mut dyn ProgressReporter,
) -> Result<(), Error> {
    // Multiple logical asset names can refer to the same destination hash.
    let mut unique = HashMap::<PathBuf, Transfer>::new();
    for item in transfers {
        let key = item.task.destination.clone();
        if let Some(previous) = unique.get(&key) {
            if previous.task.url != item.task.url
                || previous.task.checksum != item.task.checksum
                || previous.size != item.size
            {
                return Err(io::Error::other(format!(
                    "Conflicting download entries for {}.",
                    key.display()
                ))
                .into());
            }
        } else {
            unique.insert(key, item);
        }
    }
    let total = unique.len();
    let mut next_update = Instant::now();
    if let Some(first) = unique.values().next() {
        reporter.report(ProgressEvent::TaskStarted {
            label: first.task.label.clone(),
            path: first.task.destination.clone(),
        });
    }
    let mut work = stream::iter(unique.into_values().map(|item| async move {
        let result = transfer(client, &item).await;
        (item.task, result)
    }))
    .buffer_unordered(WORKERS);
    let mut completed = 0;
    let mut first_error = None;
    while let Some((task, result)) = work.next().await {
        completed += 1;
        match result {
            Ok(true) => {
                if Instant::now() >= next_update {
                    reporter.report(ProgressEvent::TaskStarted {
                        path: task.destination,
                        label: format!("{} ({completed}/{total})", task.label),
                    });
                    next_update = Instant::now() + Duration::from_millis(200);
                }
                reporter.report(ProgressEvent::TaskFinished { label: task.label });
            }
            Ok(false) => reporter.report(ProgressEvent::TaskSkipped {
                label: task.label,
                reason: if task.checksum.is_some() {
                    SkipReason::ChecksumMatched
                } else {
                    SkipReason::FileExistsWithoutChecksum
                },
            }),
            Err(error) => {
                first_error = Some(io::Error::other(format!("{}: {error}", task.label)));
                break;
            }
        }
    }
    first_error.map_or(Ok(()), |error| Err(error.into()))
}

pub(super) fn install(
    transfers: Vec<Transfer>,
    reporter: &mut dyn ProgressReporter,
) -> Result<(), Error> {
    if transfers.is_empty() {
        return Ok(());
    }
    let client = client()?;
    tauri::async_runtime::block_on(run(&client, transfers, reporter))
}

pub(super) fn append_file(
    output: &mut impl io::Write,
    path: &Path,
    hash: &mut Sha256,
) -> io::Result<u64> {
    let mut input = File::open(path)?;
    let mut buffer = vec![0; BUFFER_BYTES];
    let mut total = 0;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            return Ok(total);
        }
        hash.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
        total += read as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use tokio::{io::AsyncReadExt, net::TcpListener, task::JoinSet};

    #[tokio::test]
    async fn bounded_requests_reuse_verified_cache() -> Result<(), Error> {
        let root = tempfile::tempdir()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let total = WORKERS + 9;
        let live = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let peak_clone = peak.clone();
        let listener = tokio::spawn(async move {
            let mut requests = JoinSet::new();
            for _ in 0..total {
                let (mut socket, _) = listener.accept().await?;
                let live = live.clone();
                let peak = peak_clone.clone();
                requests.spawn(async move {
                    let mut buffer = [0; 2048];
                    socket.read(&mut buffer).await?;
                    let active = live.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(active, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(70)).await;
                    live.fetch_sub(1, Ordering::SeqCst);
                    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsolace").await
                });
            }
            while let Some(request) = requests.join_next().await {
                request??;
            }
            Ok::<_, Error>(())
        });
        let sum = format!("{:x}", Sha1::digest(b"solace"));
        let files: Vec<_> = (0..total)
            .map(|i| Transfer {
                task: DownloadTask {
                    url: format!("http://{address}/{i}"),
                    destination: root.path().join(format!("{i}.dat")),
                    checksum: Some(Checksum::Sha1(sum.clone())),
                    label: format!("test {i}"),
                },
                size: Some(6),
            })
            .collect();
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()?;
        let mut progress = |_: ProgressEvent| {};
        run(&client, files.clone(), &mut progress).await?;
        listener.await??;
        let observed = peak.load(Ordering::SeqCst);
        eprintln!(
            "Download test serviced {observed} requests concurrently (configured cap {WORKERS})."
        );
        assert!((16..=WORKERS).contains(&observed));
        // The listener is gone now. A network miss would fail here.
        run(&client, files, &mut progress).await?;
        Ok(())
    }
}
