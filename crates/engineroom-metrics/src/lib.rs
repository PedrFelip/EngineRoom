//! Medições isoladas para os harnesses opt-in de desempenho.
//!
//! O crate não depende do aplicativo nem do backend: os testes `#[ignore]` de
//! cada crate o usam como dependência de desenvolvimento. Ele oferece
//!
//! - [`Samples`]: amostras contíguas (`Vec<u64>`) com p50/p95/p99 por posto
//!   mais próximo, sem interpolação, para que o mesmo conjunto dê sempre o
//!   mesmo resultado;
//! - [`alloc::CountingAlloc`]: alocador global que conta alocações e bytes
//!   da thread atual e o pico de bytes vivos do processo;
//! - [`Report`]: linhas JSON (`ENGINE_ROOM_METRICS_OUT`) que
//!   `scripts/perf_compare.py` compara entre a base e o PR.
//!
//! Tempos são informativos (variam com a máquina); contagens são quase
//! determinísticas para o mesmo código e entrada (variações de poucos bytes
//! entre rodadas). Nenhum dos dois vira limiar de aprovação.
pub mod alloc;
mod report;
mod samples;

pub use report::{Kind, Report};
pub use samples::{Samples, Summary};
