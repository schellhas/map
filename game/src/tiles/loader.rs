//! Background tile loading: read, decode and mesh tiles on worker threads.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result};
use mapmesh::space::ChunkSpace;
use mapmesh::{Chunk, build_chunk};
use maptiles::{Archive, TileId};

const WORKER_THREADS: usize = 3;

/// A finished request. `Ok(None)` means the tile exists but produced no geometry.
pub struct Loaded {
    pub id: TileId,
    pub result: Result<Option<Chunk>>,
}

pub struct TileLoader {
    requests: Option<Sender<TileId>>,
    results: Receiver<Loaded>,
}

fn load_tile(archive: &Archive, id: TileId) -> Result<Option<Chunk>> {
    let features = archive
        .read_tile(id)
        .with_context(|| format!("reading tile {id:?}"))?;
    let center = id.center();
    let space = ChunkSpace::new(center.lat.to_radians(), center.lon.to_radians());
    Ok(build_chunk(space, &features))
}

fn work(archive: &Archive, requests: &Mutex<Receiver<TileId>>, results: &Sender<Loaded>) {
    loop {
        // Holding the lock while waiting is intended: idle workers queue up behind it.
        let next = requests
            .lock()
            .map_or(Err(mpsc::RecvError), |queue| queue.recv());
        let Ok(id) = next else { return };
        if results
            .send(Loaded {
                id,
                result: load_tile(archive, id),
            })
            .is_err()
        {
            return; // the receiving side is gone
        }
    }
}

impl TileLoader {
    #[must_use]
    pub fn spawn(archive: &Arc<Archive>) -> Self {
        let (request_sender, request_receiver) = mpsc::channel();
        let (result_sender, results) = mpsc::channel();
        let request_receiver = Arc::new(Mutex::new(request_receiver));
        for _ in 0..WORKER_THREADS {
            let (archive, requests, results) = (
                archive.clone(),
                request_receiver.clone(),
                result_sender.clone(),
            );
            thread::spawn(move || work(&archive, &requests, &results));
        }
        Self {
            requests: Some(request_sender),
            results,
        }
    }

    /// Queues `id`; requests are served in order.
    pub fn request(&self, id: TileId) {
        if let Some(sender) = &self.requests {
            // Workers only stop after the sender is dropped, so this cannot fail while alive.
            let _ = sender.send(id);
        }
    }

    /// Everything that finished since the last call.
    pub fn poll(&self) -> Vec<Loaded> {
        self.results.try_iter().collect()
    }
}

impl Drop for TileLoader {
    fn drop(&mut self) {
        self.requests.take(); // closing the queue lets the workers exit
    }
}
