//! Les cœurs que le reste du serveur laisse libres : la vitesse des encodeurs en dépend.
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex,
};

/// Le dernier relevé : inoccupé, tout (en tics).
static LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);
/// Cœurs libres, en centièmes ; `u32::MAX` : pas encore mesuré.
static FREE: AtomicU32 = AtomicU32::new(u32::MAX);

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Les cœurs où Studio peut aller : le Core en réserve à l'envoi ST 2110, toujours pleins.
fn mine(cpu: usize) -> bool {
    // SAFETY: a zeroed set filled by the kernel, then read within its size.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        let ok = libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) == 0;
        !ok || (cpu < libc::CPU_SETSIZE as usize && libc::CPU_ISSET(cpu, &set))
    }
}

/// `/proc/stat` : inoccupé et tout, sur ces cœurs.
fn count(stat: &str, mine: impl Fn(usize) -> bool) -> (u64, u64) {
    let mut r = (0, 0);
    for l in stat.lines() {
        let mut w = l.split_whitespace();
        let Some(cpu) = w.next().and_then(|c| c.strip_prefix("cpu")).and_then(|n| n.parse().ok()) else { continue };
        if !mine(cpu) {
            continue;
        }
        // user nice system idle iowait irq softirq steal
        let v: Vec<u64> = w.take(8).filter_map(|x| x.parse().ok()).collect();
        r.0 += v.iter().skip(3).take(2).sum::<u64>();
        r.1 += v.iter().sum::<u64>();
    }
    r
}

/// À appeler régulièrement : la charge depuis l'appel d'avant. `rolling` : on tourne, et nos propres encodeurs
/// fausseraient la mesure du tournage suivant.
pub fn watch(rolling: bool) {
    if rolling {
        *LAST.lock().unwrap() = None;
        return;
    }
    let now = count(&std::fs::read_to_string("/proc/stat").unwrap_or_default(), mine);
    let Some(was) = LAST.lock().unwrap().replace(now) else { return };
    let all = now.1.saturating_sub(was.1);
    if all > 0 {
        let free = now.0.saturating_sub(was.0) as f32 / all as f32 * cores() as f32;
        FREE.store((free * 100.0) as u32, Ordering::Relaxed);
    }
}

/// Les cœurs libres au dernier relevé ; tous, tant que rien n'est mesuré.
pub fn free() -> f32 {
    match FREE.load(Ordering::Relaxed) {
        u32::MAX => cores() as f32,
        n => n as f32 / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_cores_count() {
        let stat = "cpu  9 9 9 9 9 9 9 9 0 0\ncpu0 10 0 10 70 10 0 0 0 0 0\ncpu1 100 0 0 0 0 0 0 0 0 0\nintr 5";
        assert_eq!(count(stat, |_| true), (80, 200));
        assert_eq!(count(stat, |c| c == 0), (80, 100));
        assert_eq!(count("", |_| true), (0, 0));
    }
}
