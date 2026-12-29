use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResolvedClass {
    pub block_id: i64,
    pub subject_id: i64,
    pub subject_name: String,
    pub subject_color: String,
    pub start_minute: i32,
    pub duration_minutes: i32,
    pub room: String,
    pub is_overridden: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DayProgress {
    pub completed_classes: usize,
    pub total_classes: usize,
    pub percent: f64,
}

pub fn resolve_room_for_date(
    base_room: &str,
    override_room: Option<&str>,
) -> (String, bool) {
    match override_room {
        Some(room) if !room.trim().is_empty() => (room.trim().to_string(), true),
        _ => (base_room.to_string(), false),
    }
}

pub fn compute_day_snapshot(
    classes: &[ResolvedClass],
    now_minute: i32,
) -> (Option<ResolvedClass>, Option<ResolvedClass>, DayProgress) {
    let mut sorted = classes.to_vec();
    sorted.sort_by_key(|c| c.start_minute);

    let total_classes = sorted.len();
    let completed_classes = sorted
        .iter()
        .filter(|c| now_minute >= c.start_minute + c.duration_minutes)
        .count();

    let current_class = sorted
        .iter()
        .find(|c| c.start_minute <= now_minute && now_minute < c.start_minute + c.duration_minutes)
        .cloned();

    let next_class = sorted
        .iter()
        .find(|c| c.start_minute > now_minute)
        .cloned();

    let percent = if total_classes == 0 {
        0.0
    } else {
        ((completed_classes as f64 / total_classes as f64) * 10000.0).round() / 100.0
    };

    let progress = DayProgress {
        completed_classes,
        total_classes,
        percent,
    };

    (current_class, next_class, progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_class(block_id: i64, start_minute: i32, duration_minutes: i32, room: &str) -> ResolvedClass {
        ResolvedClass {
            block_id,
            subject_id: 1,
            subject_name: "Cálculo II".into(),
            subject_color: "#2563eb".into(),
            start_minute,
            duration_minutes,
            room: room.into(),
            is_overridden: false,
        }
    }

    #[test]
    fn computes_current_next_and_progress_during_day() {
        let classes = vec![
            sample_class(1, 510, 90, "B-201"), // 08:30 - 10:00
            sample_class(2, 615, 90, "C-104"), // 10:15 - 11:45
        ];

        // At 09:00 (540): class 1 in progress, class 2 is next, 0/2 completed (0%)
        let (current, next, progress) = compute_day_snapshot(&classes, 540);
        assert_eq!(current.as_ref().map(|c| c.block_id), Some(1));
        assert_eq!(next.as_ref().map(|c| c.block_id), Some(2));
        assert_eq!(progress.completed_classes, 0);
        assert_eq!(progress.total_classes, 2);
        assert_eq!(progress.percent, 0.0);

        // At 10:05 (605): between classes -> no current, class 2 is next, 1/2 completed (50%)
        let (current, next, progress) = compute_day_snapshot(&classes, 605);
        assert!(current.is_none());
        assert_eq!(next.as_ref().map(|c| c.block_id), Some(2));
        assert_eq!(progress.completed_classes, 1);
        assert_eq!(progress.percent, 50.0);
    }

    #[test]
    fn single_day_room_override_only_applies_to_matching_date() {
        let (room_overridden, is_overridden) = resolve_room_for_date("B-201", Some("Lab 3"));
        assert_eq!(room_overridden, "Lab 3");
        assert!(is_overridden);

        let (room_base, is_overridden_base) = resolve_room_for_date("B-201", None);
        assert_eq!(room_base, "B-201");
        assert!(!is_overridden_base);
    }
}
