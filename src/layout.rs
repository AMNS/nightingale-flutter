//! The page's geometry for scores that are made from Notelists.

use crate::basic_types::Ddist;

// ============================================================================
// LayoutConfig
// ============================================================================

/// Shared layout configuration for score rendering.
///
/// Matches Nightingale defaults (US Letter, rastral 5, 1" margins).
#[derive(Debug, Clone)]
pub struct LayoutConfig {
    /// Page width in points (US Letter = 612).
    pub page_width: i16,
    /// Page height in points (US Letter = 792).
    pub page_height: i16,
    /// Staff height in DDIST (rastral 5 = 384 DDIST = 24pt).
    pub staff_height: Ddist,
    /// System left margin in DDIST.
    pub system_left: Ddist,
    /// System right limit in DDIST.
    pub system_right: Ddist,
    /// System top margin in DDIST.
    pub system_top: Ddist,
    /// System-to-system vertical spacing in DDIST.
    pub inter_system: Ddist,
    /// Staff-to-staff spacing (top-to-top) in DDIST.
    pub inter_staff: Ddist,
    /// Maximum measures per system (0 = auto-fit).
    pub max_measures: usize,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        let staff_height: Ddist = 384; // 24pt = rastral 5
        let page_width: i16 = 612;
        let margin_left_pt: i16 = 72; // 1"
        let margin_right_pt: i16 = 54;
        let margin_top_pt: i16 = 72;
        Self {
            page_width,
            page_height: 792,
            staff_height,
            system_left: margin_left_pt * 16,
            system_right: (page_width - margin_right_pt) * 16,
            system_top: margin_top_pt * 16,
            inter_system: 2800,
            inter_staff: staff_height * 5 / 2, // 2.5x staff height
            max_measures: 4,
        }
    }
}

impl LayoutConfig {
    /// Usable music width in DDIST (system_right - system_left).
    pub fn content_width(&self) -> Ddist {
        self.system_right - self.system_left
    }

    /// Inter-line distance in DDIST (staff_height / 4 for 5-line staff).
    pub fn d_line_sp(&self) -> Ddist {
        self.staff_height / 4
    }

    /// How many systems fit on one page.
    pub fn systems_per_page(&self, num_staves: usize) -> usize {
        let system_height = self.staff_height + (num_staves as Ddist - 1) * self.inter_staff;
        let usable_height = (self.page_height * 16) - self.system_top;
        let count = usable_height / self.inter_system.max(system_height + 200);
        (count as usize).max(1)
    }

    /// Standard staff metrics for AStaff records.
    /// Returns (ledger_width, note_head_width, frac_beam_width, flag_leading).
    pub fn staff_metrics(&self) -> (Ddist, Ddist, Ddist, Ddist) {
        let ls = self.d_line_sp();
        (ls, ls, ls / 2, 0)
    }
}
