//! Posição da cápsula por monitor, canto e escala (DPI).

use crate::settings::Corner;

/// Margem entre a cápsula e a borda da área de trabalho, em pixels lógicos.
pub const MARGIN: f64 = 24.0;
/// Margem menor no centro superior, para a cápsula ficar rente ao topo.
pub const TOP_CENTER_MARGIN: f64 = 10.0;

#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub name: String,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: u32,
    pub work_h: u32,
    pub scale: f64,
    pub primary: bool,
}

/// Monitor pedido; se não existir mais, o principal; sem principal, o primeiro.
pub fn pick_monitor<'a>(monitors: &'a [MonitorInfo], wanted: Option<&str>) -> Option<&'a MonitorInfo> {
    wanted
        .and_then(|w| monitors.iter().find(|m| m.name == w))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
}

/// Posição em pixels físicos do canto superior esquerdo da cápsula.
pub fn capsule_position(m: &MonitorInfo, corner: Corner, width: u32, height: u32) -> (i32, i32) {
    let scale = if m.scale.is_finite() && m.scale > 0.0 { m.scale } else { 1.0 };
    let margin = (MARGIN * scale).round() as i32;
    let w = (width as f64 * scale).round() as i32;
    let h = (height as f64 * scale).round() as i32;
    let left = m.work_x + margin;
    let top = m.work_y + margin;
    let right = m.work_x + m.work_w as i32 - margin - w;
    let bottom = m.work_y + m.work_h as i32 - margin - h;
    match corner {
        Corner::TopCenter => (
            m.work_x + (m.work_w as i32 - w) / 2,
            m.work_y + (TOP_CENTER_MARGIN * scale).round() as i32,
        ),
        Corner::TopLeft => (left, top),
        Corner::TopRight => (right, top),
        Corner::BottomLeft => (left, bottom),
        Corner::BottomRight => (right, bottom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, w: u32, h: u32, scale: f64, primary: bool) -> MonitorInfo {
        MonitorInfo { name: name.into(), work_x: x, work_y: 0, work_w: w, work_h: h, scale, primary }
    }

    #[test]
    fn centro_superior() {
        let m = mon("A", 0, 1920, 1040, 1.0, true);
        assert_eq!(capsule_position(&m, Corner::TopCenter, 200, 64), (860, 10));
        let m = mon("B", 1920, 2560, 1400, 1.5, false);
        assert_eq!(capsule_position(&m, Corner::TopCenter, 200, 64), (1920 + 1130, 15));
    }

    #[test]
    fn bottom_right_100pct() {
        let m = mon("A", 0, 1920, 1040, 1.0, true);
        assert_eq!(capsule_position(&m, Corner::BottomRight, 260, 96), (1636, 920));
    }

    #[test]
    fn bottom_right_150pct() {
        let m = mon("A", 0, 2880, 1560, 1.5, true);
        assert_eq!(capsule_position(&m, Corner::BottomRight, 260, 96), (2454, 1380));
    }

    #[test]
    fn top_left_second_monitor_offset() {
        let m = mon("B", 1920, 1920, 1040, 1.0, false);
        assert_eq!(capsule_position(&m, Corner::TopLeft, 260, 96), (1944, 24));
    }

    #[test]
    fn top_right_and_bottom_left() {
        let m = mon("A", 0, 1920, 1040, 1.0, true);
        assert_eq!(capsule_position(&m, Corner::TopRight, 260, 96), (1636, 24));
        assert_eq!(capsule_position(&m, Corner::BottomLeft, 260, 96), (24, 920));
    }

    #[test]
    fn missing_monitor_falls_back_to_primary() {
        let ms = [mon("A", 0, 1920, 1040, 1.0, false), mon("B", 1920, 1920, 1040, 1.0, true)];
        assert_eq!(pick_monitor(&ms, Some("Z")).unwrap().name, "B");
        assert_eq!(pick_monitor(&ms, Some("A")).unwrap().name, "A");
        assert_eq!(pick_monitor(&ms, None).unwrap().name, "B");
    }

    #[test]
    fn no_primary_uses_first() {
        let ms = [mon("A", 0, 1920, 1040, 1.0, false), mon("B", 1920, 1920, 1040, 1.0, false)];
        assert_eq!(pick_monitor(&ms, None).unwrap().name, "A");
    }

    #[test]
    fn empty_list_none() {
        assert!(pick_monitor(&[], Some("A")).is_none());
    }
}
