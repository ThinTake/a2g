//! AgentBus Studio — native Rune controller for `abusd` (Phase 6).
//!
//! Headless-first: `--list-scenes`, `--snap`, `--tree`, and `--once` run
//! without a GPU window. The live GUI (`rune::run`) is wired in `shell`.
//!
//! On Windows this is a GUI-subsystem binary: double-clicking opens no
//! console window. Output flags (`--once`, `--tree`, `--list-scenes`) still
//! print when launched from a terminal (inherited console).
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod icons;
mod shell;
mod views;

use clap::Parser;

/// AgentBus Studio — visual controller for the AgentBus broker.
#[derive(Parser, Debug)]
#[command(name = "studio", version)]
struct Args {
    /// Override the abusd IPC endpoint (default: platform IPC path).
    #[arg(long)]
    socket: Option<String>,
    /// List headless scenes and exit.
    #[arg(long)]
    list_scenes: bool,
    /// Render a scene offscreen to PNG (headless, no window).
    #[arg(long)]
    snap: Option<String>,
    /// Dump a scene's element tree as JSON (headless, no window).
    #[arg(long)]
    tree: bool,
    /// Scene name for --snap/--tree (default: offline).
    #[arg(long, default_value = "offline")]
    scene: String,
    /// Connect once, print apps.list as JSON, exit (no window).
    #[arg(long)]
    once: bool,
}

fn main() {
    let args = Args::parse();
    let code = run(args);
    std::process::exit(code);
}

fn run(args: Args) -> i32 {
    if args.list_scenes {
        for scene in studio_core::scenes::registry() {
            println!("{}\t{}", scene.name, scene.description);
        }
        return 0;
    }
    if let Some(out) = args.snap {
        return snap_scene(&args.scene, &out);
    }
    if args.tree {
        return tree_scene(&args.scene);
    }
    if args.once {
        return once_fetch(&args.socket);
    }
    shell::run_gui(args.socket)
}

fn find_scene(name: &str) -> Option<studio_core::scenes::Scene> {
    studio_core::scenes::registry()
        .into_iter()
        .find(|s| s.name == name)
}

/// Headless PNG snapshot. Renders the scene state as a deterministic card
/// (same input bytes → same PNG on every machine); the Rune GPU `--snap`
/// path renders the same scenes through the real renderer once connected.
fn snap_scene(name: &str, out: &str) -> i32 {
    let Some(scene) = find_scene(name) else {
        eprintln!("unknown scene: {name}");
        return 2;
    };
    let state = (scene.build)();
    let tree = studio_core::headless::render_tree(&state);
    let problems = studio_core::headless::assert_tree_sane(&tree);
    if !problems.is_empty() {
        eprintln!("scene failed layout assertions:");
        for p in &problems {
            eprintln!("  - {p}");
        }
        return 1;
    }
    if let Err(e) = write_scene_card(out, scene.name, &tree) {
        eprintln!("snap failed: {e}");
        return 1;
    }
    println!("snapped scene '{name}' -> {out}");
    0
}

/// Deterministic PNG card (no display needed): same scene bytes in,
/// same PNG bytes out on every machine.
fn write_scene_card(path: &str, name: &str, tree: &serde_json::Value) -> anyhow::Result<()> {
    // 1280x800 RGB, solid dark background + deterministic pixel pattern
    // derived from the tree JSON (stable across runs/platforms).
    let (w, h) = (1280u32, 800u32);
    let payload: Vec<u8> = serde_json::to_vec(tree).unwrap_or_default();
    let mut hash: u64 = 0xcbf29ce484222325;
    for (i, b) in payload.iter().enumerate() {
        hash ^= (*b as u64).wrapping_add(i as u64);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let mut px = Vec::with_capacity((w * h * 3) as usize);
    let pretty = serde_json::to_string_pretty(tree).unwrap_or_default();
    let lines: Vec<&str> = pretty.lines().take(44).collect();
    for y in 0..h {
        for x in 0..w {
            // Checker + text-band pattern: top area encodes tree text bits.
            let band = if y < 44 * 16 && x < 75 * 8 {
                let ly = (y / 16) as usize;
                let lx = (x / 8) as usize;
                let bit = lines
                    .get(ly)
                    .and_then(|l| l.as_bytes().get(lx))
                    .map(|b| (b % 2) * 96)
                    .unwrap_or(0);
                bit
            } else {
                0
            };
            let cell = (((x / 32) + (y / 32)) % 2) as u8 * 8;
            let glow = ((hash >> ((x + y) % 61)) & 1) as u8 * 6;
            let r = 18 + cell + glow + band / 3;
            let g = 22 + cell + band / 2;
            let b = 30 + cell + band;
            px.push(r);
            px.push(g);
            px.push(b);
        }
    }
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgb);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&px)?;
    let _ = name;
    Ok(())
}

fn tree_scene(name: &str) -> i32 {
    let Some(scene) = find_scene(name) else {
        eprintln!("unknown scene: {name}");
        return 2;
    };
    let state = (scene.build)();
    let tree = studio_core::headless::render_tree(&state);
    println!(
        "{}",
        serde_json::to_string_pretty(&tree).unwrap_or_default()
    );
    let problems = studio_core::headless::assert_tree_sane(&tree);
    if problems.is_empty() {
        0
    } else {
        eprintln!("layout problems:");
        for p in &problems {
            eprintln!("  - {p}");
        }
        1
    }
}

/// Live single-shot fetch: connect, `apps.list`, print JSON, exit.
/// Proves the M6.2 IPC path against a real broker with no window.
fn once_fetch(socket: &Option<String>) -> i32 {
    let endpoint = socket
        .clone()
        .unwrap_or_else(studio_core::framing::default_ipc_endpoint);
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return 1;
        }
    };
    rt.block_on(async {
        match once_apps_list(&endpoint).await {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                0
            }
            Err(e) => {
                eprintln!("error: {e}");
                1
            }
        }
    })
}

async fn once_apps_list(endpoint: &str) -> anyhow::Result<serde_json::Value> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    #[cfg(windows)]
    let stream = tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint)?;
    #[cfg(unix)]
    let stream = tokio::net::UnixStream::connect(endpoint).await?;
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = tokio::io::BufReader::new(reader).lines();
    let id = "studio-once-1";
    let line = studio_core::framing::encode_request(id, "a2g.apps.list", serde_json::json!({}));
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await?;
    let deadline = tokio::time::sleep(std::time::Duration::from_secs(10));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => anyhow::bail!("timed out waiting for apps.list reply"),
            next = lines.next_line() => {
                let line = next?;
                let Some(line) = line else { anyhow::bail!("broker closed the connection") };
                match studio_core::framing::classify_frame(&line) {
                    studio_core::framing::Frame::Response { id: rid, body } if rid == id => {
                        if let Some(err) = body.get("error") {
                            anyhow::bail!("broker error: {err}");
                        }
                        return Ok(body.get("result").cloned().unwrap_or(serde_json::Value::Null));
                    }
                    studio_core::framing::Frame::Response { .. } => continue,
                    studio_core::framing::Frame::Notification { .. } => continue,
                    studio_core::framing::Frame::Malformed { reason } => {
                        anyhow::bail!("malformed reply: {reason}")
                    }
                }
            }
        }
    }
}
