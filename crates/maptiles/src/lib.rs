//! Tiled, level-of-detail archive (`.mtiles`) for world-scale vector map data.
//!
//! [`TileBuilder`] distributes features over a pyramid of tiles and writes an
//! archive; [`Archive`] opens one and reads tiles with positional reads, so a
//! single instance can be shared between loader threads. [`ShardedBuilder`] produces the same
//! archive for inputs too large for memory, using disk buckets.

mod archive;
mod budget;
mod builder;
mod bytes;
pub mod codec;
mod error;
mod format;
mod journal;
pub mod lod;
mod positional;
mod quant;
pub mod sharded;
pub mod simplify;
mod spool;
mod tile_id;
mod writer;

pub use archive::{Archive, TileEntry};
pub use builder::TileBuilder;
pub use error::{ArchiveError, CodecError};
pub use sharded::{ShardOptions, ShardPlan, ShardedBuilder, SpoolState, TileState};
pub use tile_id::{MAX_LEVEL, TileId};
pub use writer::{ArchiveWriter, BuildStats, EncodedTile};
