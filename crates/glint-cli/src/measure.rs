//! `glint-cli measure`: how long one look at the current desktop takes. Sends no input, keeps no
//! picture, and prints times and counts only, never names or titles.
use glint_win::{apps, capture, uia};
use serde_json::{Value, json};
use std::time::Instant;

/// The value that `p` percent of the sorted samples do not exceed.
fn percentile(sorted: &[f64], p: usize) -> f64 {
    let rank = (sorted.len() * p).div_ceil(100).max(1);
    sorted.get(rank - 1).copied().unwrap_or(0.0)
}

fn row(what: &str, note: String, mut ms: Vec<f64>) -> (String, Value) {
    ms.sort_by(f64::total_cmp);
    let (p50, p95) = (percentile(&ms, 50), percentile(&ms, 95));
    let text = format!("{what:<16} p50 {p50:>7.1} ms   p95 {p95:>7.1} ms   {note}\n");
    let value = json!({ "what": what, "p50_ms": p50, "p95_ms": p95, "runs": ms.len() });
    (text, value)
}

/// A masked picture of the main screen as the agent sends it, in bytes.
fn shoot(u: &uia::Uia, screen: glint_win::Rect) -> glint_win::Result<usize> {
    let img = uia::grab_masked(u, screen)?;
    let jpeg = capture::encode_jpeg(&img, capture::AGENT_MAX_SIDE, capture::AGENT_QUALITY)?;
    Ok(jpeg.len())
}

pub fn run(runs: usize) -> Result<(String, Value), String> {
    let _ = glint_win::window::set_dpi_aware();
    let err = |e: glint_win::Error| e.message();
    let mut u = uia::Uia::new().map_err(err)?;
    let screen = *capture::monitors().first().ok_or("No monitor.")?;
    let front = apps::foreground().ok_or("No front window.")?.hwnd;
    let windows = apps::list_windows();
    let (mut one, mut all, mut shot) = (Vec::new(), Vec::new(), Vec::new());
    let (mut both, mut glance) = (Vec::new(), Vec::new());
    let (mut listed, mut failed, mut bytes) = (0, 0, 0);
    // the first read of a program starts its accessibility tree
    let _ = u.snapshot(front);
    for _ in 0..runs {
        let t = Instant::now();
        let nodes = u.snapshot(front).unwrap_or_default();
        one.push(t.elapsed().as_secs_f64() * 1000.0);
        listed = nodes.iter().filter(|n| n.is_control).count();
        for w in &windows {
            let t = Instant::now();
            failed += usize::from(u.snapshot(w.hwnd).is_err());
            all.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let t = Instant::now();
        bytes = shoot(&u, screen).map_err(err)?;
        shot.push(t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        std::thread::scope(|s| {
            let taken = s.spawn(move || shoot(&uia::Uia::new()?, screen));
            let _ = u.snapshot(front);
            taken.join().expect("capture")
        })
        .map_err(err)?;
        both.push(t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        let _ = capture::glance(screen);
        glance.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let rows = [
        row("controls, front", format!("{listed} controls"), one),
        row(
            "controls, each",
            format!("{} windows, {failed} failed reads", windows.len()),
            all,
        ),
        row("capture", format!("{} KB", bytes / 1024), shot),
        row("both at once", "controls and capture".into(), both),
        row("glance", "one poll of the pixels".into(), glance),
    ];
    let (text, values): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    Ok((text.concat(), json!(values)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles() {
        let v: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!((percentile(&v, 50), percentile(&v, 95)), (10.0, 19.0));
        assert_eq!((percentile(&[7.0], 95), percentile(&[], 50)), (7.0, 0.0));
    }
}
