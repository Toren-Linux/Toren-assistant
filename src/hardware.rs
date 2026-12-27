//! How the computer is doing right now. This is the one thing an AI can ask
//! for: it writes the word, and gets this text. It only reads, takes nothing
//! from the AI, and holds no names of people, files or networks.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const LOOK: Duration = Duration::from_millis(700);

fn text(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text: String = text.trim().chars().filter(|c| !c.is_control() || *c == '\n').take(100_000).collect();
    (!text.is_empty()).then_some(text)
}

fn number(path: impl AsRef<Path>) -> Option<f64> {
    text(path)?.parse().ok()
}

fn entries(dir: &str) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

fn gb(bytes: f64) -> String {
    let gb = bytes / 1024f64.powi(3);
    if gb < 10.0 { format!("{gb:.1} GB") } else { format!("{gb:.0} GB") }
}

/// Busy and all time of the processor since the start.
fn ticks(stat: &str) -> Option<(f64, f64)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let n: Vec<f64> = line.split_whitespace().filter_map(|n| n.parse().ok()).take(8).collect();
    let all: f64 = n.iter().sum();
    (n.len() == 8).then(|| (all - n[3] - n[4], all))
}

/// Name, processor time and memory pages of a program, from /proc/PID/stat.
fn program(stat: &str) -> Option<(String, f64, f64)> {
    // the name can have spaces and brackets in it
    let (start, end) = (stat.find('(')?, stat.rfind(')')?);
    let rest: Vec<&str> = stat.get(end + 1..)?.split_whitespace().collect();
    let n = |i: usize| rest.get(i)?.parse::<f64>().ok();
    Some((stat.get(start + 1..end)?.into(), n(11)? + n(12)?, n(21)?))
}

fn programs() -> HashMap<u32, (String, f64, f64)> {
    let pid = |p: &PathBuf| p.file_name()?.to_str()?.parse().ok();
    entries("/proc").iter().filter_map(|p| Some((pid(p)?, program(&text(p.join("stat"))?)?))).collect()
}

/// A sensor chip's first temperature: the one for the whole part.
fn heat(chips: &[&str]) -> Option<f64> {
    let all = entries("/sys/class/hwmon");
    chips.iter().find_map(|chip| {
        let dir = all.iter().find(|d| text(d.join("name")).as_deref() == Some(chip))?;
        number(dir.join("temp1_input")).map(|t| t / 1000.0)
    })
}

fn processor(busy: Option<f64>) -> String {
    let info = text("/proc/cpuinfo").unwrap_or_default();
    let name = info.lines().find_map(|l| l.strip_prefix("model name")?.split_once(": ")).map_or("unknown", |(_, n)| n);
    let count = info.lines().filter(|l| l.starts_with("processor")).count();
    let mut out = format!("{name}, {count} threads");
    if let Some(busy) = busy {
        out += &format!(", {busy:.0}% busy");
    }
    let speeds: Vec<f64> = entries("/sys/devices/system/cpu").iter().filter_map(|c| number(c.join("cpufreq/scaling_cur_freq"))).collect();
    if let Some(top) = speeds.iter().copied().reduce(f64::max) {
        out += &format!(", fastest core at {:.1} GHz", top / 1e6);
    }
    if let Some(t) = heat(&["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"]) {
        out += &format!(", {t:.0} °C");
    }
    if let Some(load) = text("/proc/loadavg") {
        out += &format!(", load {}", load.split(' ').take(3).collect::<Vec<_>>().join(" "));
    }
    out
}

fn memory(info: &str) -> Option<String> {
    let of = |name: &str| info.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.split_whitespace().next()?.parse::<f64>().ok()).map(|k| k * 1024.0);
    let (total, free) = (of("MemTotal")?, of("MemAvailable")?);
    let mut out = format!("{} of {} used, {} available", gb(total - free), gb(total), gb(free));
    if let (Some(all), Some(free)) = (of("SwapTotal").filter(|s| *s > 0.0), of("SwapFree")) {
        out += &format!("; swap {} of {} used", gb(all - free), gb(all));
    }
    Some(out)
}

fn graphics() -> Vec<String> {
    let mut out = Vec::new();
    for card in entries("/sys/class/drm") {
        let name = card.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.strip_prefix("card").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let device = card.join("device");
        let asleep = text(device.join("power/runtime_status")).as_deref() == Some("suspended");
        match text(device.join("vendor")).as_deref() {
            Some("0x10de") => {
                let model = entries("/proc/driver/nvidia/gpus").iter().find_map(|g| {
                    let info = text(g.join("information"))?;
                    Some(info.lines().find_map(|l| l.strip_prefix("Model:"))?.trim().to_string())
                });
                let model = model.unwrap_or("NVIDIA".into());
                // asking it anything would wake it and cost battery
                out.push(if asleep { format!("{model}: asleep, which saves power") } else { nvidia().unwrap_or(format!("{model}: awake")) });
            }
            vendor => {
                let model = match vendor {
                    Some("0x8086") => "Intel",
                    Some("0x1002") => "AMD",
                    _ => continue,
                };
                let mut line = format!("{model}: {}", if asleep { "asleep" } else { "awake" });
                if let Some(busy) = number(device.join("gpu_busy_percent")).filter(|_| !asleep) {
                    line += &format!(", {busy:.0}% busy");
                }
                if let Some(speed) = number(card.join("gt_act_freq_mhz")).or(number(card.join("gt_cur_freq_mhz"))) {
                    line += &if speed == 0.0 { ", idle".into() } else { format!(", {speed:.0} MHz") };
                }
                if let Some(t) = heat(&["amdgpu"]).filter(|_| model == "AMD" && !asleep) {
                    line += &format!(", {t:.0} °C");
                }
                out.push(line);
            }
        }
    }
    out
}

fn nvidia() -> Option<String> {
    let ask = "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw";
    let out = Command::new("timeout").args(["5", "nvidia-smi", ask, "--format=csv,noheader,nounits"]).output().ok()?;
    let line = String::from_utf8_lossy(&out.stdout).lines().next()?.to_string();
    let v: Vec<&str> = line.split(", ").collect();
    (v.len() == 6).then(|| format!("{}: {}% busy, {} of {} MB used, {} °C, {} W", v[0], v[1], v[2], v[3], v[4], v[5]))
}

fn fans() -> Vec<String> {
    let mut out = Vec::new();
    for chip in entries("/sys/class/hwmon") {
        for n in 1..=8 {
            let Some(speed) = number(chip.join(format!("fan{n}_input"))) else { continue };
            let name = text(chip.join(format!("fan{n}_label"))).unwrap_or(format!("fan {n}")).replace('_', " ");
            out.push(if speed == 0.0 { format!("{name} stands still") } else { format!("{name} {speed:.0} rpm") });
        }
    }
    out
}

fn storage() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = Vec::new();
    for line in text("/proc/mounts").unwrap_or_default().lines() {
        let part: Vec<&str> = line.split(' ').collect();
        let (Some(from), Some(at)) = (part.first(), part.get(1)) else { continue };
        if !from.starts_with("/dev/") || from.starts_with("/dev/loop") || seen.contains(&from.to_string()) {
            continue;
        }
        seen.push(from.to_string());
        let Ok(path) = CString::new(at.replace("\\040", " ")) else { continue };
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut s) } != 0 {
            continue;
        }
        let (all, free) = (s.f_blocks as f64 * s.f_frsize as f64, s.f_bavail as f64 * s.f_frsize as f64);
        // the small one the computer starts from says nothing
        if all < 4e9 {
            continue;
        }
        // a stick's place holds the name its owner gave it
        let place = if *at == "/" { "system" } else if at.starts_with("/home") { "home" } else { "another drive" };
        out.push(format!("{place}: {} free of {}", gb(free), gb(all)));
    }
    if let Some(t) = heat(&["nvme", "drivetemp"]) {
        out.push(format!("drive at {t:.0} °C"));
    }
    out
}

fn battery(dir: &Path) -> Option<String> {
    let of = |name: &str| number(dir.join(name));
    let status = text(dir.join("status")).unwrap_or_default().to_lowercase();
    let mut out = format!("{:.0}%, {status}", of("capacity")?);
    // some tell energy, some charge: with the voltage both become watts
    let volt = of("voltage_now").unwrap_or(0.0) / 1e6;
    let (now, full, new, flow) = match of("energy_now") {
        Some(now) => (now, of("energy_full"), of("energy_full_design"), of("power_now")),
        None => (of("charge_now").unwrap_or(0.0) * volt, of("charge_full").map(|v| v * volt), of("charge_full_design").map(|v| v * volt), of("current_now").map(|v| v * volt)),
    };
    if let Some(flow) = flow.map(f64::abs).filter(|f| *f > 0.0) {
        out += &format!(" at {:.1} W", flow / 1e6);
        let hours = match status.as_str() {
            "discharging" => now / flow,
            "charging" => (full.unwrap_or(0.0) - now) / flow,
            _ => 0.0,
        };
        if hours > 0.0 && hours < 48.0 {
            let min = (hours * 60.0).round();
            out += &format!(", about {:.0} h {:.0} min {}", (min / 60.0).floor(), min % 60.0, if status == "charging" { "until full" } else { "left" });
        }
    }
    if let (Some(full), Some(new)) = (full, new.filter(|n| *n > 0.0)) {
        out += &format!(", still holds {:.0}% of what it did when new", full / new * 100.0);
    }
    if let Some(cycles) = of("cycle_count").filter(|c| *c > 0.0) {
        out += &format!(", {cycles:.0} cycles");
    }
    if let Some(end) = of("charge_control_end_threshold").filter(|e| *e < 100.0) {
        out += &format!(", set to stop charging at {end:.0}%");
    }
    Some(out)
}

fn busiest(before: &HashMap<u32, (String, f64, f64)>, now: &HashMap<u32, (String, f64, f64)>, total: f64) -> Vec<String> {
    let mut all: HashMap<&str, (f64, f64)> = HashMap::new();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64;
    for (pid, (name, time, pages)) in now {
        let one = all.entry(name).or_default();
        one.0 += before.get(pid).filter(|b| b.0 == *name).map_or(0.0, |b| time - b.1);
        one.1 += pages * page;
    }
    let mut all: Vec<_> = all.into_iter().filter(|(n, _)| *n != "toren-assistant").map(|(n, (t, m))| (n, t / total.max(1.0) * 100.0, m)).collect();
    let say = |(n, t, m): &(&str, f64, f64)| format!("{n} ({t:.0}% processor, {} memory)", gb(*m));
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<String> = all.iter().take(5).filter(|p| p.1 >= 1.0).map(say).collect();
    all.sort_by(|a, b| b.2.total_cmp(&a.2));
    for p in all.iter().take(5).map(say) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

pub fn status() -> String {
    let (stat, before) = (text("/proc/stat"), programs());
    std::thread::sleep(LOOK);
    let (then, after) = (text("/proc/stat"), programs());
    let span = stat.as_deref().and_then(ticks).zip(then.as_deref().and_then(ticks)).map(|(a, b)| (b.0 - a.0, b.1 - a.1));
    let busy = span.filter(|s| s.1 > 0.0).map(|(busy, all)| busy / all * 100.0);

    let mut out = Vec::new();
    let mut say = |name: &str, what: String| {
        if !what.is_empty() {
            out.push(format!("{name}: {what}"));
        }
    };
    let id = |n: &str| text(format!("/sys/class/dmi/id/{n}")).unwrap_or_default();
    let up = text("/proc/uptime").and_then(|u| u.split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0) / 60.0;
    say("Computer", format!("{} {}, on for {:.0} h {:.0} min", id("sys_vendor"), id("product_name"), (up / 60.0).floor(), (up % 60.0).floor()));
    say("Processor", processor(busy));
    say("Memory", memory(&text("/proc/meminfo").unwrap_or_default()).unwrap_or_default());
    say("Graphics", graphics().join("; "));
    say("Fans", fans().join("; "));
    say("Storage", storage().join("; "));
    for power in entries("/sys/class/power_supply") {
        // a mouse or a phone has one too
        let own = text(power.join("scope")).as_deref() != Some("Device");
        if text(power.join("type")).as_deref() == Some("Battery") {
            say(if own { "Battery" } else { "Battery of a mouse, keyboard or headset" }, battery(&power).unwrap_or_default());
        } else if text(power.join("type")).as_deref() == Some("Mains") {
            say("Charger", if number(power.join("online")) == Some(1.0) { "plugged in" } else { "not plugged in" }.into());
        }
    }
    say("Power profile", text("/sys/firmware/acpi/platform_profile").unwrap_or_default());
    say("Busiest programs", busiest(&before, &after, span.map_or(0.0, |s| s.1)).join("; "));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_is_read_right() {
        assert_eq!(ticks("cpu  10 0 10 70 10 0 0 0 5 5\ncpu0 1"), Some((20.0, 100.0)));
        let stat = "42 (a (b) c) S 1 1 1 0 -1 4194304 1 0 0 0 7 3 0 0 20 0 1 0 100 5000 250 1844";
        assert_eq!(program(stat), Some(("a (b) c".into(), 10.0, 250.0)));
        assert_eq!(program("nonsense"), None);
        let m = memory("MemTotal: 16777216 kB\nMemFree: 1 kB\nMemAvailable: 12582912 kB\nSwapTotal: 0 kB").unwrap();
        assert_eq!(m, "4.0 GB of 16 GB used, 12 GB available");
    }

    #[test]
    fn a_battery_that_tells_charge_is_understood() {
        let dir = std::env::temp_dir().join(format!("toren-battery-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (name, v) in [("status", "Discharging"), ("capacity", "50"), ("voltage_now", "15000000"), ("charge_now", "2000000"), ("charge_full", "4000000"),
            ("charge_full_design", "5000000"), ("current_now", "1000000"), ("cycle_count", "0"), ("charge_control_end_threshold", "80")] {
            fs::write(dir.join(name), v).unwrap();
        }
        let said = battery(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(said.unwrap(), "50%, discharging at 15.0 W, about 2 h 0 min left, still holds 80% of what it did when new, set to stop charging at 80%");
    }
}
