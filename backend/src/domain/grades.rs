use serde::Serialize;

#[derive(Debug, Clone, Copy)]
pub struct GradeInput {
    pub weight_percent: Option<f64>,
    pub grade: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GradeSummary {
    pub current_average: Option<f64>,
    pub evaluated_weight: f64,
    pub total_weight: f64,
    pub needed_for_pass: Option<f64>,
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn calculate_subject_grades(items: &[GradeInput], passing_grade: f64) -> GradeSummary {
    let mut total_weight = 0.0;
    let mut evaluated_weight = 0.0;
    let mut weighted_sum = 0.0;

    for item in items {
        let Some(weight) = item.weight_percent else {
            continue;
        };
        total_weight += weight;
        if let Some(grade) = item.grade {
            evaluated_weight += weight;
            weighted_sum += weight * grade;
        }
    }

    let current_average = if evaluated_weight > 0.0 {
        Some(round2(weighted_sum / evaluated_weight))
    } else {
        None
    };

    let remaining = (100.0 - evaluated_weight).max(0.0);
    let needed_for_pass = if remaining > 0.0 {
        Some(round2((passing_grade * 100.0 - weighted_sum) / remaining))
    } else {
        None
    };

    GradeSummary {
        current_average,
        evaluated_weight: round2(evaluated_weight),
        total_weight: round2(total_weight),
        needed_for_pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_weighted_average_and_needed_grade_for_4_0() {
        let items = vec![
            GradeInput {
                weight_percent: Some(30.0),
                grade: Some(5.0),
            },
            GradeInput {
                weight_percent: Some(20.0),
                grade: Some(3.5),
            },
            GradeInput {
                weight_percent: Some(50.0),
                grade: None,
            },
        ];

        let summary = calculate_subject_grades(&items, 4.0);
        assert_eq!(summary.evaluated_weight, 50.0);
        assert_eq!(summary.total_weight, 100.0);
        assert_eq!(summary.current_average, Some(4.4));
        assert_eq!(summary.needed_for_pass, Some(3.6));
    }

    #[test]
    fn handles_zero_evaluated_and_unweighted_tasks() {
        let items = vec![
            GradeInput {
                weight_percent: None,
                grade: None,
            },
            GradeInput {
                weight_percent: Some(40.0),
                grade: None,
            },
        ];

        let summary = calculate_subject_grades(&items, 4.0);
        assert_eq!(summary.evaluated_weight, 0.0);
        assert_eq!(summary.total_weight, 40.0);
        assert_eq!(summary.current_average, None);
        assert_eq!(summary.needed_for_pass, Some(4.0));
    }

    #[test]
    fn handles_full_100_percent_evaluated_without_div_by_zero() {
        let items = vec![
            GradeInput {
                weight_percent: Some(60.0),
                grade: Some(5.0),
            },
            GradeInput {
                weight_percent: Some(40.0),
                grade: Some(5.5),
            },
        ];

        let summary = calculate_subject_grades(&items, 4.0);
        assert_eq!(summary.evaluated_weight, 100.0);
        assert_eq!(summary.total_weight, 100.0);
        assert_eq!(summary.current_average, Some(5.2));
        assert_eq!(summary.needed_for_pass, None);
    }
}
