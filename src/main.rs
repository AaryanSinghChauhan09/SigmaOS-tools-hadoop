//! SigmaOS-tools-hadoop — HDFS block split/store/reconstruct CLI.
//!
//! Commands:
//!   write <file> --block-size N --nodes a,b,c --store <path>
//!        split file into replicated blocks, persist block store
//!   info <store>     block count, sizes, replica placement
//!   cat <store>      verify checksums and reconstruct original bytes

use std::io::Write;
use std::process::ExitCode;
use SigmaOS_tools_hadoop::{HadoopBlockManager, HdfsBlock};

fn load_blocks(path: &str) -> Result<Vec<HdfsBlock>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("bad store: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: hadoop write|info|cat ...");
        return ExitCode::from(2);
    }
    match args[0].as_str() {
        "write" => {
            let mut block_size = 67108864usize;
            let mut nodes = Vec::new();
            let mut store = String::new();
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--block-size" => {
                        block_size = args
                            .get(i + 1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(block_size);
                        i += 1;
                    }
                    "--nodes" => {
                        if let Some(n) = args.get(i + 1) {
                            nodes = n.split(',').map(|s| s.to_string()).collect();
                        }
                        i += 1;
                    }
                    "--store" => {
                        if let Some(s) = args.get(i + 1) {
                            store = s.clone();
                        }
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
            }
            if store.is_empty() {
                eprintln!("write needs --store <path>");
                return ExitCode::from(2);
            }
            let data = match std::fs::read(&args[1]) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("error reading {}: {e}", args[1]);
                    return ExitCode::FAILURE;
                }
            };
            let mut mgr = HadoopBlockManager::new(block_size, 2);
            let blocks = mgr.split_and_replicate(&data, &nodes);
            if let Err(e) = mgr.verify_and_reconstruct(&blocks) {
                eprintln!("internal verify failed: {e}");
                return ExitCode::FAILURE;
            }
            match serde_json::to_string_pretty(&blocks) {
                Ok(json) => {
                    if let Err(e) = std::fs::write(&store, json) {
                        eprintln!("error writing store: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                Err(e) => {
                    eprintln!("serialize error: {e}");
                    return ExitCode::FAILURE;
                }
            }
            println!(
                "wrote {} bytes as {} blocks (block_size={} replicas<=2) -> {}",
                data.len(),
                blocks.len(),
                block_size,
                store
            );
            for b in &blocks {
                println!(
                    "  block {}: {} bytes checksum={:#x} replicas={:?}",
                    b.block_id,
                    b.data.len(),
                    b.checksum,
                    b.replicas
                );
            }
            ExitCode::SUCCESS
        }
        "info" => match load_blocks(&args[1]) {
            Ok(blocks) => {
                let total: usize = blocks.iter().map(|b| b.data.len()).sum();
                println!(
                    "blocks={} total_bytes={} nodes={:?}",
                    blocks.len(),
                    total,
                    blocks
                        .iter()
                        .flat_map(|b| b.replicas.iter().cloned())
                        .collect::<std::collections::BTreeSet<_>>()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        "cat" => match load_blocks(&args[1]) {
            Ok(blocks) => {
                let mgr = HadoopBlockManager::new(67108864, 2);
                match mgr.verify_and_reconstruct(&blocks) {
                    Ok(data) => {
                        let mut out = std::io::stdout().lock();
                        if out.write_all(&data).is_err() {
                            return ExitCode::SUCCESS;
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("corruption: {e}");
                        ExitCode::FAILURE
                    }
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("unknown command: {}", args[0]);
            ExitCode::from(2)
        }
    }
}
