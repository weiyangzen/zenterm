//! `zenpi`-compatible auto-format 3-column BentoBox presets & `BentoLayoutSpec` v1 codec
//! (`C-ZT-V180-ZENPI-SYNERGY-SPEC` §3.1).
//!
//! Pure arithmetic & serde only — zero UI dependencies, `#![forbid(unsafe_code)]`.
//! Mirrors `zenpi/src/layout.rs`'s five responsive presets (`Project`, `Goal`, `Learn`,
//! `Review`, `Session`) so switching `Freeform ↔ Preset ↔ Dashboard` preserves live PTYs
//! and round-trips byte-faithfully between `zenterm` and `zenpi`.

use crate::{Axis, BlockId, LayoutNode, LayoutState, NodeId, Rect};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;
pub use zenterm_view_api::{BENTO_LAYOUT_SCHEMA_VERSION, DashboardFilter, PageViewMode, PresetKind};

/// Hard size cap on a serialized `BentoLayoutSpec` document.
pub const MAX_BENTO_SPEC_BYTES: usize = 256 * 1024;
/// Breakpoint where compact (2-column) activates.
pub const PRESET_COMPACT_WIDTH: f32 = 800.0;
/// Breakpoint where standard (3-column) activates.
pub const PRESET_STANDARD_WIDTH: f32 = 1000.0;
/// Breakpoint where wide (3-column full) activates.
pub const PRESET_WIDE_WIDTH: f32 = 1600.0;

/// Column position in a 3-column `zenpi` preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetColumn {
    Left,
    Center,
    Right,
}

/// Responsive breakpoint matching `zenpi/src/layout.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresetBreakpoint {
    Zero,
    Narrow,
    Compact,
    Standard,
    Wide,
}

impl PresetBreakpoint {
    /// Classify a logical pixel viewport width/height (10 px ≈ 1 terminal cell).
    pub fn for_size(width: f32, height: f32) -> Self {
        if width <= 0.0 || height <= 0.0 {
            Self::Zero
        } else if width < PRESET_COMPACT_WIDTH {
            Self::Narrow
        } else if width < PRESET_STANDARD_WIDTH {
            Self::Compact
        } else if width < PRESET_WIDE_WIDTH {
            Self::Standard
        } else {
            Self::Wide
        }
    }
}

/// Percentage weights for Left / Center / Right columns (sum = 100).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetRatios {
    pub left: u16,
    pub center: u16,
    pub right: u16,
}

impl Default for PresetRatios {
    fn default() -> Self {
        Self {
            left: 30,
            center: 45,
            right: 25,
        }
    }
}

impl PresetRatios {
    pub const TOTAL: u16 = 100;
    pub const MIN: u16 = 5;
    pub const MAX: u16 = 90;

    /// Validate that every column sits in `[MIN, MAX]` and sums to `TOTAL`.
    pub fn is_valid(self) -> bool {
        self.left >= Self::MIN
            && self.center >= Self::MIN
            && self.right >= Self::MIN
            && self.left <= Self::MAX
            && self.center <= Self::MAX
            && self.right <= Self::MAX
            && self.left.saturating_add(self.center).saturating_add(self.right) == Self::TOTAL
    }

    /// Normalize arbitrary positive weights into a bounded 100-point triple.
    pub fn bounded(self) -> Self {
        let weights = [
            u32::from(self.left.max(1)),
            u32::from(self.center.max(1)),
            u32::from(self.right.max(1)),
        ];
        let sum_w: u32 = weights.iter().sum();
        let mut vals = [
            ((u32::from(Self::TOTAL) * weights[0]) / sum_w).clamp(u32::from(Self::MIN), u32::from(Self::MAX))
                as u16,
            ((u32::from(Self::TOTAL) * weights[1]) / sum_w).clamp(u32::from(Self::MIN), u32::from(Self::MAX))
                as u16,
            ((u32::from(Self::TOTAL) * weights[2]) / sum_w).clamp(u32::from(Self::MIN), u32::from(Self::MAX))
                as u16,
        ];
        let mut total: u16 = vals.iter().sum();
        while total < Self::TOTAL {
            if let Some(v) = vals.iter_mut().find(|v| **v < Self::MAX) {
                *v += 1;
                total += 1;
            } else {
                break;
            }
        }
        while total > Self::TOTAL {
            if let Some(v) = vals.iter_mut().find(|v| **v > Self::MIN) {
                *v -= 1;
                total -= 1;
            } else {
                break;
            }
        }
        Self {
            left: vals[0],
            center: vals[1],
            right: vals[2],
        }
    }
}

/// Center-column row weight overrides matching `BentoLayoutSpec` v1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowWeights {
    #[serde(default = "default_gantt_weight")]
    pub gantt: u16,
    #[serde(default = "default_execution_weight")]
    pub execution: u16,
}

const fn default_gantt_weight() -> u16 {
    70
}
const fn default_execution_weight() -> u16 {
    30
}

impl Default for RowWeights {
    fn default() -> Self {
        Self {
            gantt: 70,
            execution: 30,
        }
    }
}

/// Static specification of one named slot in a `zenpi` preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetSlotSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub column: PresetColumn,
    pub row: u8,
    pub row_weight: u16,
    pub optional: bool,
}

const fn slot(
    id: &'static str,
    label: &'static str,
    column: PresetColumn,
    row: u8,
    row_weight: u16,
    optional: bool,
) -> PresetSlotSpec {
    PresetSlotSpec {
        id,
        label,
        column,
        row,
        row_weight,
        optional,
    }
}

const PROJECT_SLOTS: &[PresetSlotSpec] = &[
    slot(
        "project_conversation",
        "Agent Chat",
        PresetColumn::Left,
        0,
        55,
        false,
    ),
    slot("resources", "Resources", PresetColumn::Left, 1, 45, false),
    slot("arch", "Architecture", PresetColumn::Left, 2, 40, false),
    slot("gantt", "Blueprint / Gantt", PresetColumn::Center, 0, 100, false),
    slot("execution", "Execution", PresetColumn::Center, 1, 30, false),
    slot("browser", "Preview", PresetColumn::Right, 0, 55, true),
    slot("terminal", "Terminal", PresetColumn::Right, 1, 45, true),
];

const GOAL_SLOTS: &[PresetSlotSpec] = &[
    slot("goal_conversation", "Goal Chat", PresetColumn::Left, 0, 50, false),
    slot("resources", "Resources", PresetColumn::Left, 1, 25, false),
    slot(
        "project_conversation",
        "Project Chat",
        PresetColumn::Left,
        2,
        25,
        false,
    ),
    slot("arch", "Architecture", PresetColumn::Left, 3, 20, false),
    slot("gantt", "Gantt", PresetColumn::Center, 0, 70, false),
    slot("execution", "Execution", PresetColumn::Center, 1, 30, false),
    slot("event_timeline", "Timeline", PresetColumn::Center, 2, 30, false),
    slot("browser", "Preview", PresetColumn::Right, 0, 55, true),
    slot("terminal", "Terminal", PresetColumn::Right, 1, 45, true),
];

const LEARN_SLOTS: &[PresetSlotSpec] = &[
    slot(
        "learn_conversation",
        "Learn Chat",
        PresetColumn::Left,
        0,
        45,
        false,
    ),
    slot("learn_resources", "Sources", PresetColumn::Left, 1, 35, false),
    slot("learn_queue", "Queue", PresetColumn::Left, 2, 20, false),
    slot("learn_mapping", "1:1 Mapping", PresetColumn::Center, 0, 65, false),
    slot("evidence", "Evidence", PresetColumn::Center, 1, 35, false),
    slot("browser", "Preview", PresetColumn::Right, 0, 55, true),
    slot("terminal", "Terminal", PresetColumn::Right, 1, 45, true),
];

const REVIEW_SLOTS: &[PresetSlotSpec] = &[
    slot(
        "review_conversation",
        "Review Chat",
        PresetColumn::Left,
        0,
        45,
        false,
    ),
    slot("checks", "Checks", PresetColumn::Left, 1, 35, false),
    slot("approval_queue", "Approvals", PresetColumn::Left, 2, 20, false),
    slot("diff", "Diff", PresetColumn::Center, 0, 100, false),
    slot("terminal", "Terminal", PresetColumn::Right, 0, 55, true),
    slot("browser", "Preview", PresetColumn::Right, 1, 45, true),
];

const SESSION_SLOTS: &[PresetSlotSpec] = &[
    slot("session_list", "Sessions", PresetColumn::Left, 0, 45, false),
    slot(
        "session_conversation",
        "Session Chat",
        PresetColumn::Left,
        1,
        35,
        false,
    ),
    slot("replay_controls", "Replay", PresetColumn::Left, 2, 20, false),
    slot("event_timeline", "Timeline", PresetColumn::Center, 0, 65, false),
    slot("gantt", "Plan", PresetColumn::Center, 1, 35, false),
    slot("browser", "Preview", PresetColumn::Right, 0, 55, true),
    slot("terminal", "Terminal", PresetColumn::Right, 1, 45, true),
];

/// Canonical slot layout matching `zenpi/src/layout.rs::LayoutPreset::for_tab`.
pub fn preset_slots(kind: PresetKind) -> &'static [PresetSlotSpec] {
    match kind {
        PresetKind::Project => PROJECT_SLOTS,
        PresetKind::Goal => GOAL_SLOTS,
        PresetKind::Learn => LEARN_SLOTS,
        PresetKind::Review => REVIEW_SLOTS,
        PresetKind::Session => SESSION_SLOTS,
    }
}

/// Serialized preset section of [`BentoLayoutSpec`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetLayoutSpec {
    pub kind: PresetKind,
    #[serde(default)]
    pub ratios: PresetRatios,
    #[serde(default)]
    pub row_weights: RowWeights,
    #[serde(default)]
    pub collapsed: Vec<String>,
    #[serde(default)]
    pub slot_bindings: BTreeMap<String, String>,
}

/// Serialized freeform split tree node in [`BentoLayoutSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FreeformNodeSpec {
    Leaf {
        slot_id: String,
    },
    Split {
        #[serde(default)]
        id: NodeId,
        axis: Axis,
        ratio: f32,
        first: Box<FreeformNodeSpec>,
        second: Box<FreeformNodeSpec>,
    },
}

impl FreeformNodeSpec {
    /// Convert a [`LayoutNode`] into the portable wire format.
    pub fn from_layout_node(node: &LayoutNode) -> Self {
        match node {
            LayoutNode::Leaf { block, .. } => Self::Leaf {
                slot_id: block.as_str().to_owned(),
            },
            LayoutNode::Split {
                id,
                axis,
                ratio,
                first,
                second,
            } => Self::Split {
                id: *id,
                axis: *axis,
                ratio: *ratio,
                first: Box::new(Self::from_layout_node(first)),
                second: Box::new(Self::from_layout_node(second)),
            },
        }
    }

    fn validate(&self, depth: usize) -> Result<(), PresetError> {
        if depth > 256 {
            return Err(PresetError::InvalidTree(
                "freeform split depth exceeds 256".into(),
            ));
        }
        match self {
            Self::Leaf { slot_id } => {
                if slot_id.trim().is_empty() || slot_id.len() > 128 {
                    return Err(PresetError::InvalidTree("empty or oversized leaf slot_id".into()));
                }
                Ok(())
            }
            Self::Split {
                ratio, first, second, ..
            } => {
                if !ratio.is_finite() || *ratio < crate::MIN_RATIO || *ratio > crate::MAX_RATIO {
                    return Err(PresetError::InvalidTree(format!(
                        "ratio {ratio} outside [{}, {}]",
                        crate::MIN_RATIO,
                        crate::MAX_RATIO
                    )));
                }
                first.validate(depth + 1)?;
                second.validate(depth + 1)
            }
        }
    }
}

/// Serialized freeform section of [`BentoLayoutSpec`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreeformLayoutSpec {
    #[serde(default)]
    pub root: Option<FreeformNodeSpec>,
    #[serde(default)]
    pub magnified: Option<String>,
}

/// Serialized dashboard section of [`BentoLayoutSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DashboardLayoutSpec {
    #[serde(default)]
    pub filter: DashboardFilter,
    #[serde(default)]
    pub selected_agent: Option<String>,
    #[serde(default = "default_true")]
    pub headless_suspend_vt: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for DashboardLayoutSpec {
    fn default() -> Self {
        Self {
            filter: DashboardFilter::All,
            selected_agent: None,
            headless_suspend_vt: true,
        }
    }
}

/// Shared zero-coupling `BentoLayoutSpec` v1 (`zenterm` ↔ `zenpi`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BentoLayoutSpec {
    pub schema_version: u32,
    pub mode: PageViewMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<PresetLayoutSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freeform: Option<FreeformLayoutSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dashboard: Option<DashboardLayoutSpec>,
}

impl BentoLayoutSpec {
    /// Capture a `Freeform` spec from a live [`LayoutState`].
    pub fn from_freeform(state: &LayoutState) -> Self {
        Self {
            schema_version: BENTO_LAYOUT_SCHEMA_VERSION,
            mode: PageViewMode::Freeform,
            preset: None,
            freeform: Some(FreeformLayoutSpec {
                root: state.root.as_ref().map(FreeformNodeSpec::from_layout_node),
                magnified: state.magnified.as_ref().map(|b| b.as_str().to_owned()),
            }),
            dashboard: None,
        }
    }

    /// Construct a `Preset` spec.
    pub fn from_preset(preset: PresetLayoutSpec) -> Self {
        Self {
            schema_version: BENTO_LAYOUT_SCHEMA_VERSION,
            mode: PageViewMode::Preset,
            preset: Some(preset),
            freeform: None,
            dashboard: None,
        }
    }

    /// Validate schema version, ratios, weights, collapsed slots, and tree bounds.
    pub fn validate(&self) -> Result<(), PresetError> {
        if self.schema_version != BENTO_LAYOUT_SCHEMA_VERSION {
            return Err(PresetError::SchemaVersion {
                found: self.schema_version,
                expected: BENTO_LAYOUT_SCHEMA_VERSION,
            });
        }
        if let Some(p) = &self.preset {
            if !p.ratios.is_valid() {
                return Err(PresetError::InvalidRatios(p.ratios));
            }
            if !(1..=1000).contains(&p.row_weights.gantt) || !(1..=1000).contains(&p.row_weights.execution) {
                return Err(PresetError::InvalidRowWeights);
            }
            if p.collapsed.len() > 64 {
                return Err(PresetError::InvalidTree("too many collapsed slots".into()));
            }
            let valid: BTreeSet<&str> = preset_slots(p.kind).iter().map(|s| s.id).collect();
            for c in &p.collapsed {
                if !valid.contains(c.as_str()) {
                    return Err(PresetError::UnknownSlot {
                        kind: p.kind,
                        slot: c.clone(),
                    });
                }
            }
            for k in p.slot_bindings.keys() {
                if !valid.contains(k.as_str()) {
                    return Err(PresetError::UnknownSlot {
                        kind: p.kind,
                        slot: k.clone(),
                    });
                }
            }
        }
        if let Some(ff) = &self.freeform
            && let Some(root) = &ff.root
        {
            root.validate(0)?;
        }
        Ok(())
    }

    /// Fail-closed decode of a bounded JSON document.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, PresetError> {
        if bytes.len() > MAX_BENTO_SPEC_BYTES {
            return Err(PresetError::Oversize {
                len: bytes.len(),
                max: MAX_BENTO_SPEC_BYTES,
            });
        }
        let spec: Self = serde_json::from_slice(bytes).map_err(|e| PresetError::Json(e.to_string()))?;
        spec.validate()?;
        Ok(spec)
    }

    /// Validate and serialize to bounded pretty JSON.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, PresetError> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| PresetError::Json(e.to_string()))?;
        if bytes.len() > MAX_BENTO_SPEC_BYTES {
            return Err(PresetError::Oversize {
                len: bytes.len(),
                max: MAX_BENTO_SPEC_BYTES,
            });
        }
        Ok(bytes)
    }
}

/// Typed validation errors for [`BentoLayoutSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PresetError {
    #[error("unsupported bento spec schema_version {found} (expected {expected})")]
    SchemaVersion { found: u32, expected: u32 },
    #[error("bento spec exceeds maximum size ({len} > {max} bytes)")]
    Oversize { len: usize, max: usize },
    #[error("invalid preset column ratios: {0:?}")]
    InvalidRatios(PresetRatios),
    #[error("invalid preset row weights")]
    InvalidRowWeights,
    #[error("unknown slot `{slot}` for preset `{kind}`")]
    UnknownSlot { kind: PresetKind, slot: String },
    #[error("invalid freeform tree: {0}")]
    InvalidTree(String),
    #[error("bento spec JSON error: {0}")]
    Json(String),
}

/// Computed logical-pixel rectangle for one preset slot.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetRect {
    pub spec: PresetSlotSpec,
    pub rect: Rect,
}

/// Complete responsive preset geometry output.
#[derive(Clone, Debug, PartialEq)]
pub struct PresetGeometry {
    pub kind: PresetKind,
    pub breakpoint: PresetBreakpoint,
    pub slots: Vec<PresetRect>,
    /// X coordinates of column separators inside `area` (0, 1, or 2 dividers).
    pub column_dividers: Vec<f32>,
}

/// Compute responsive 3-column Bento geometry for `kind` inside `area` with gutter `gap`.
pub fn compute_preset_rects(
    kind: PresetKind,
    ratios: PresetRatios,
    row_weights: RowWeights,
    collapsed: &BTreeSet<String>,
    area: Rect,
    gap: f32,
) -> PresetGeometry {
    let bp = PresetBreakpoint::for_size(area.w, area.h);
    if bp == PresetBreakpoint::Zero {
        return PresetGeometry {
            kind,
            breakpoint: bp,
            slots: Vec::new(),
            column_dividers: Vec::new(),
        };
    }
    let gap = gap.max(0.0);
    let ratios = if ratios.is_valid() {
        ratios
    } else {
        ratios.bounded()
    };
    let all = preset_slots(kind);

    let visible_in = |col: PresetColumn| -> Vec<PresetSlotSpec> {
        let mut v: Vec<PresetSlotSpec> = all
            .iter()
            .copied()
            .filter(|s| s.column == col && !collapsed.contains(s.id))
            .collect();
        v.sort_by_key(|s| s.row);
        v
    };

    if bp == PresetBreakpoint::Narrow {
        // Pick primary slot (first non-collapsed Center, else Left, else Right).
        let primary = visible_in(PresetColumn::Center)
            .into_iter()
            .next()
            .or_else(|| visible_in(PresetColumn::Left).into_iter().next())
            .or_else(|| visible_in(PresetColumn::Right).into_iter().next());
        let slots = primary
            .into_iter()
            .map(|spec| PresetRect { spec, rect: area })
            .collect();
        return PresetGeometry {
            kind,
            breakpoint: bp,
            slots,
            column_dividers: Vec::new(),
        };
    }

    let left_items = visible_in(PresetColumn::Left);
    let center_items = visible_in(PresetColumn::Center);
    let right_items = if bp == PresetBreakpoint::Compact {
        Vec::new()
    } else {
        visible_in(PresetColumn::Right)
    };

    let mut cols: Vec<(u16, Vec<PresetSlotSpec>)> = Vec::with_capacity(3);
    if !left_items.is_empty() {
        cols.push((ratios.left, left_items));
    }
    if !center_items.is_empty() {
        cols.push((ratios.center, center_items));
    }
    if !right_items.is_empty() {
        cols.push((ratios.right, right_items));
    }
    if cols.is_empty() {
        return PresetGeometry {
            kind,
            breakpoint: bp,
            slots: Vec::new(),
            column_dividers: Vec::new(),
        };
    }

    let total_w: u32 = cols.iter().map(|(w, _)| u32::from(*w)).sum();
    let usable_w = (area.w - gap * (cols.len().saturating_sub(1) as f32)).max(0.0);
    let mut x = area.x;
    let mut slots = Vec::new();
    let mut column_dividers = Vec::new();

    for (ci, (cw, items)) in cols.iter().enumerate() {
        let col_w = if ci + 1 == cols.len() {
            (area.x + area.w - x).max(0.0)
        } else {
            usable_w * (f32::from(*cw) / total_w as f32)
        };
        let eff_weights: Vec<u32> = items
            .iter()
            .map(|s| match s.id {
                "gantt" if kind == PresetKind::Goal => u32::from(row_weights.gantt.max(1)),
                "execution" if kind == PresetKind::Goal => u32::from(row_weights.execution.max(1)),
                _ => u32::from(s.row_weight.max(1)),
            })
            .collect();
        let sum_rw: u32 = eff_weights.iter().sum();
        let usable_h = (area.h - gap * (items.len().saturating_sub(1) as f32)).max(0.0);
        let mut y = area.y;
        for (ri, (spec, rw)) in items.iter().copied().zip(eff_weights.iter()).enumerate() {
            let row_h = if ri + 1 == items.len() {
                (area.y + area.h - y).max(0.0)
            } else {
                usable_h * (*rw as f32 / sum_rw as f32)
            };
            slots.push(PresetRect {
                spec,
                rect: Rect::new(x, y, col_w, row_h),
            });
            y += row_h + gap;
        }
        x += col_w;
        if ci + 1 < cols.len() {
            column_dividers.push(x + gap * 0.5);
            x += gap;
        }
    }

    PresetGeometry {
        kind,
        breakpoint: bp,
        slots,
        column_dividers,
    }
}

/// Deterministic zero-restart mapping from live blocks to a preset's named slots.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotAssignment {
    pub bindings: BTreeMap<String, BlockId>,
    pub overflow: Vec<BlockId>,
}

/// Bind `live_blocks` to `kind`'s slots while preserving valid `existing` bindings.
///
/// Extra blocks beyond the slot count are parked cleanly in `overflow` (never closed/restarted).
pub fn map_blocks_to_preset(
    kind: PresetKind,
    existing: &BTreeMap<String, BlockId>,
    live_blocks: &[BlockId],
) -> SlotAssignment {
    let slots = preset_slots(kind);
    let live_set: BTreeSet<&BlockId> = live_blocks.iter().collect();
    let mut bindings = BTreeMap::new();
    let mut used = BTreeSet::new();

    // 1. Preserve valid existing bindings first.
    for spec in slots {
        if let Some(bid) = existing.get(spec.id)
            && live_set.contains(bid)
            && used.insert(bid.clone())
        {
            bindings.insert(spec.id.to_owned(), bid.clone());
        }
    }

    // 2. Bind remaining live blocks into open slots in canonical priority order
    //    (required slots first, then optional terminal/preview slots).
    let mut slot_order: Vec<&PresetSlotSpec> = slots.iter().collect();
    slot_order.sort_by_key(|s| (s.optional, s.row, s.column as u8));
    let remaining: Vec<BlockId> = live_blocks
        .iter()
        .filter(|b| !used.contains(*b))
        .cloned()
        .collect();
    let mut iter = remaining.into_iter();

    for spec in slot_order {
        if bindings.contains_key(spec.id) {
            continue;
        }
        if let Some(bid) = iter.next() {
            bindings.insert(spec.id.to_owned(), bid);
        }
    }

    let overflow = iter.collect();
    SlotAssignment { bindings, overflow }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bento_spec_round_trip_and_fail_closed_validation() {
        let mut bindings = BTreeMap::new();
        bindings.insert("gantt".into(), "blk-1".into());
        let spec = BentoLayoutSpec::from_preset(PresetLayoutSpec {
            kind: PresetKind::Goal,
            ratios: PresetRatios {
                left: 28,
                center: 42,
                right: 30,
            },
            row_weights: RowWeights {
                gantt: 70,
                execution: 30,
            },
            collapsed: vec!["browser".into()],
            slot_bindings: bindings,
        });
        let bytes = spec.to_json_bytes().expect("serialize");
        let back = BentoLayoutSpec::from_json_bytes(&bytes).expect("round trip");
        assert_eq!(back, spec);

        // Wrong schema_version rejected.
        let bad_ver = br#"{"schema_version":99,"mode":"freeform"}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_ver),
            Err(PresetError::SchemaVersion { found: 99, .. })
        ));

        // Unknown field rejected.
        let bad_field = br#"{"schema_version":1,"mode":"freeform","evil":true}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_field),
            Err(PresetError::Json(_))
        ));
        let bad_ratio_field =
            br#"{"schema_version":1,"mode":"preset","preset":{"kind":"project","ratios":{"left":30,"center":45,"right":25,"evil":1}}}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_ratio_field),
            Err(PresetError::Json(_))
        ));
        let bad_rw_field =
            br#"{"schema_version":1,"mode":"preset","preset":{"kind":"project","row_weights":{"gantt":70,"execution":30,"evil":1}}}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_rw_field),
            Err(PresetError::Json(_))
        ));
        let bad_node_field =
            br#"{"schema_version":1,"mode":"freeform","freeform":{"root":{"kind":"leaf","slot_id":"blk-1","evil":true}}}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_node_field),
            Err(PresetError::Json(_))
        ));

        // Bad ratio sum rejected.
        let bad_ratio = br#"{"schema_version":1,"mode":"preset","preset":{"kind":"project","ratios":{"left":50,"center":50,"right":50}}}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_ratio),
            Err(PresetError::InvalidRatios(_))
        ));

        // Unknown slot rejected.
        let bad_slot =
            br#"{"schema_version":1,"mode":"preset","preset":{"kind":"review","collapsed":["gantt"]}}"#;
        assert!(matches!(
            BentoLayoutSpec::from_json_bytes(bad_slot),
            Err(PresetError::UnknownSlot { .. })
        ));
    }

    #[test]
    fn responsive_preset_geometry_matches_breakpoints() {
        let area = Rect::new(0.0, 0.0, 1400.0, 900.0);
        let collapsed = BTreeSet::from(["browser".to_owned()]);
        let g = compute_preset_rects(
            PresetKind::Project,
            PresetRatios::default(),
            RowWeights::default(),
            &collapsed,
            area,
            4.0,
        );
        assert_eq!(g.breakpoint, PresetBreakpoint::Standard);
        assert_eq!(g.column_dividers.len(), 2);
        assert!(!g.slots.iter().any(|s| s.spec.id == "browser"));
        assert!(g.slots.iter().any(|s| s.spec.id == "terminal"));

        // Compact collapses Right column.
        let compact = compute_preset_rects(
            PresetKind::Project,
            PresetRatios::default(),
            RowWeights::default(),
            &BTreeSet::new(),
            Rect::new(0.0, 0.0, 900.0, 700.0),
            4.0,
        );
        assert_eq!(compact.breakpoint, PresetBreakpoint::Compact);
        assert_eq!(compact.column_dividers.len(), 1);
        assert!(!compact.slots.iter().any(|s| s.spec.column == PresetColumn::Right));

        // Narrow shows 1 primary slot.
        let narrow = compute_preset_rects(
            PresetKind::Project,
            PresetRatios::default(),
            RowWeights::default(),
            &BTreeSet::new(),
            Rect::new(0.0, 0.0, 640.0, 480.0),
            4.0,
        );
        assert_eq!(narrow.breakpoint, PresetBreakpoint::Narrow);
        assert_eq!(narrow.slots.len(), 1);
        assert_eq!(narrow.slots[0].spec.id, "gantt");
    }

    #[test]
    fn slot_binding_preserves_existing_and_parks_overflow() {
        let blocks: Vec<BlockId> = (1..=9).map(|i| BlockId::from(format!("b{i}"))).collect();
        let existing = BTreeMap::from([("terminal".to_owned(), blocks[5].clone())]);
        let assigned = map_blocks_to_preset(PresetKind::Project, &existing, &blocks);
        assert_eq!(assigned.bindings.get("terminal"), Some(&blocks[5]));
        assert_eq!(assigned.bindings.len(), 7);
        assert_eq!(assigned.overflow.len(), 2);
    }
}
