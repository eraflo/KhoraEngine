// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! What `cargo xtask bench` reads, compares and records, on measures made up
//! here, on criterion's own files, and on the repository's recorded measures.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};
use xtask::bench::{
    append, change_name, cpu_name, date_of, exactly, read_results, Change, Measure, Taken, Verdict,
};

/// The number of the next folder made by this process.
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A throwaway folder, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    /// Makes an empty folder.
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "khora-xtask-bench-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary folder");
        Self(path)
    }

    /// Writes `text` in the file `path` of the folder, and returns its whole path.
    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().expect("a file is in a folder"))
            .expect("the folder is made");
        std::fs::write(&path, text).expect("the file is written");
        path
    }

    /// Writes the two files criterion leaves for the bench `name`, in the folder `at`.
    fn result(&self, at: &str, name: &str, estimates: &Value) {
        self.write(&format!("{at}/benchmark.json"), &benchmark(name));
        self.write(&format!("{at}/estimates.json"), &estimates.to_string());
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Returns criterion's `benchmark.json` of the bench `name`.
fn benchmark(name: &str) -> String {
    let (group, function) = name.split_once('/').unwrap_or((name, ""));
    json!({
        "group_id": group,
        "function_id": function,
        "value_str": null,
        "throughput": null,
        "full_id": name,
        "directory_name": name.to_lowercase(),
        "title": name,
    })
    .to_string()
}

/// Returns one estimate as criterion writes it.
fn estimate([low, middle, high]: [f64; 3]) -> Value {
    json!({
        "confidence_interval": {
            "confidence_level": 0.95,
            "lower_bound": low,
            "upper_bound": high,
        },
        "point_estimate": middle,
        "standard_error": 8.4,
    })
}

/// Returns criterion's `estimates.json` with this mean and this slope, `null` when there is none.
fn estimates(mean: [f64; 3], slope: Option<[f64; 3]>) -> Value {
    json!({
        "mean": estimate(mean),
        "median": estimate([1.0, 2.0, 3.0]),
        "median_abs_dev": estimate([4.0, 5.0, 6.0]),
        "slope": slope.map(estimate),
        "std_dev": estimate([7.0, 8.0, 9.0]),
    })
}

/// Returns a line of the bench `name`, as a run on this machine records it.
fn measure(name: &str, taken: Taken) -> Measure {
    Measure {
        change: "feat(data): a change".to_owned(),
        commit: "bfecd4f5".to_owned(),
        date: "2026-12-31".to_owned(),
        cpu: "AMD Ryzen 7 5800X 8-Core Processor".to_owned(),
        build: "release, no LTO, 16 codegen units".to_owned(),
        source: "cargo bench".to_owned(),
        name: name.to_owned(),
        taken,
    }
}

/// Returns a time of this middle, its bounds 1 % away.
fn us(middle: f64) -> Taken {
    // Few decimals: a long number may read back one rounding error away.
    let rounded = |value: f64| (value * 1e4).round() / 1e4;
    Taken::Us([rounded(middle * 0.99), middle, rounded(middle * 1.01)])
}

/// Returns the line of the measures file that holds `measure`.
fn line(measure: &Measure) -> String {
    let mut line = json!({
        "change": measure.change,
        "commit": measure.commit,
        "date": measure.date,
        "cpu": measure.cpu,
        "build": measure.build,
        "source": measure.source,
        "name": measure.name,
    });
    match measure.taken {
        Taken::Us(us) => line["us"] = json!(us),
        Taken::Kib(kib) => line["kib"] = json!(kib),
    }
    line.to_string()
}

/// Returns the measures of a whole measures file.
fn measures(text: &str) -> Vec<Measure> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{line}: {error}")))
        .collect()
}

/// Returns the change of a bench from `before` to `now`.
fn change(before: Taken, now: Taken) -> Change {
    Change {
        name: "a".to_owned(),
        before,
        now,
    }
}

/// Checks what is said of a bench that goes from `before` to `now`, and of one that goes back.
fn assert_verdict(before: Taken, now: Taken, expected: Verdict) {
    let back = match expected {
        Verdict::Slower => Verdict::Faster,
        Verdict::Faster => Verdict::Slower,
        Verdict::Same => Verdict::Same,
    };
    assert_eq!(
        change(before, now).verdict(),
        expected,
        "{before:?} {now:?}"
    );
    assert_eq!(change(now, before).verdict(), back, "{now:?} {before:?}");
}

/// Checks that `taken` is this time, to a rounding error.
fn assert_us(taken: Taken, expected: [f64; 3]) {
    let Taken::Us(us) = taken else {
        panic!("{taken:?} is not a time");
    };
    for (got, expected) in us.iter().zip(expected) {
        assert!((got - expected).abs() < 1e-9, "{us:?}, not {expected}");
    }
}

/// Returns the names a filter matches, read back from its text.
///
/// Panics when a character with a meaning in a regex is not escaped.
fn names_matched(filter: &str) -> Vec<String> {
    let inner = filter
        .strip_prefix("^(?:")
        .and_then(|rest| rest.strip_suffix(")$"))
        .unwrap_or_else(|| panic!("{filter} is not anchored"));
    let mut names = vec![String::new()];
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        let literal = match character {
            '|' => {
                names.push(String::new());
                continue;
            }
            '\\' => {
                let escaped = characters.next().expect("a character follows a backslash");
                assert!(
                    escaped.is_ascii_punctuation(),
                    "\\{escaped} is not a plain character in {filter}"
                );
                escaped
            }
            _ => {
                assert!(
                    !".+*?()[]{}^$".contains(character),
                    "{character} is not escaped in {filter}"
                );
                character
            }
        };
        names.last_mut().expect("a name is open").push(literal);
    }
    names
}

/// Returns the repository's recorded measures.
fn recorded() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../benchmarks/measures.jsonl");
    std::fs::read_to_string(path).expect("the measures file reads")
}

/// Returns the measure a line of the measures file holds, read field by field.
fn by_hand(line: &str) -> Measure {
    let line: Value = serde_json::from_str(line).expect("the line is JSON");
    let text = |key: &str| line[key].as_str().expect("a text").to_owned();
    let number = |value: &Value| value.as_f64().expect("a number");
    let taken = match line.get("kib") {
        Some(kib) => Taken::Kib(number(kib)),
        None => Taken::Us([0, 1, 2].map(|index| number(&line["us"][index]))),
    };
    Measure {
        change: text("change"),
        commit: text("commit"),
        date: text("date"),
        cpu: text("cpu"),
        build: text("build"),
        source: text("source"),
        name: text("name"),
        taken,
    }
}

#[test]
fn a_time_has_its_three_values_and_a_memory_size_is_its_own_bounds() {
    let time = Taken::Us([1.0, 2.0, 4.0]);
    assert_eq!([time.low(), time.middle(), time.high()], [1.0, 2.0, 4.0]);
    let memory = Taken::Kib(7.5);
    assert_eq!(
        [memory.low(), memory.middle(), memory.high()],
        [7.5, 7.5, 7.5]
    );
}

#[test]
fn a_measure_run_again_keeps_the_lower_middle_with_its_own_bounds() {
    let slow = Taken::Us([1.0, 20.0, 21.0]);
    let fast = Taken::Us([9.0, 10.0, 30.0]);
    assert_eq!(slow.best_of(fast), fast);
    assert_eq!(fast.best_of(slow), fast);
    let (small, large) = (Taken::Kib(1.0), Taken::Kib(2.0));
    assert_eq!(large.best_of(small), small);
    assert_eq!(small.best_of(large), small);
}

#[test]
fn a_measure_is_told_by_its_middle_in_the_unit_that_reads_best() {
    for (taken, told) in [
        (Taken::Us([0.0; 3]), "0.0 ns"),
        (Taken::Us([0.001, 0.0025, 5.0]), "2.5 ns"),
        (Taken::Us([0.1, 0.5, 2000.0]), "500.0 ns"),
        (Taken::Us([0.5, 1.0, 1.5]), "1.0 µs"),
        (Taken::Us([5.8093, 5.8364, 5.8713]), "5.8 µs"),
        (Taken::Us([998.0, 999.0, 1001.0]), "999.0 µs"),
        (Taken::Us([999.0, 1000.0, 1001.0]), "1.0 ms"),
        (Taken::Us([627_000.0; 3]), "627.0 ms"),
        (Taken::Kib(0.5), "0.5 KiB"),
        (Taken::Kib(1023.0), "1023.0 KiB"),
        (Taken::Kib(1024.0), "1.0 MiB"),
        (Taken::Kib(21_130.0), "20.6 MiB"),
    ] {
        assert_eq!(taken.to_string(), told);
    }
}

#[test]
fn a_measure_told_in_a_column_fills_its_width() {
    let time = Taken::Us([1.0, 1.5, 2.0]);
    assert_eq!(format!("{time:>10}|"), "    1.5 µs|");
    assert_eq!(format!("{time:<10}|"), "1.5 µs    |");
    assert_eq!(format!("{:>10}|", Taken::Kib(2048.0)), "   2.0 MiB|");
    assert_eq!(format!("{time:>3}|"), "1.5 µs|");
}

#[test]
fn every_line_of_the_recorded_measures_reads() {
    let text = recorded();
    let lines: Vec<Measure> = text.lines().map(by_hand).collect();
    assert!(!lines.is_empty(), "no measure is recorded");
    assert_eq!(measures(&text), lines);
}

#[test]
fn a_line_without_a_unit_a_bound_or_a_field_is_not_a_measure() {
    let good: Value = serde_json::from_str(&line(&measure("a", us(1.0)))).expect("JSON");
    let without = |key: &str| {
        let mut line = good.clone();
        line.as_object_mut().expect("an object").remove(key);
        line
    };
    let mut two_values = good.clone();
    two_values["us"] = json!([1.0, 2.0]);
    for bad in [without("us"), without("cpu"), without("name"), two_values] {
        let read = serde_json::from_str::<Measure>(&bad.to_string());
        assert!(read.is_err(), "{bad} reads as {read:?}");
    }
}

#[test]
fn measures_are_added_to_a_file_that_is_created_when_absent() {
    let folder = Folder::new();
    let path = folder.0.join("measures.jsonl");
    let added = [
        measure(
            "Scene \"load\", 10k \\ é\nentities",
            Taken::Us([1.5, 2.25, 3.5]),
        ),
        measure("Memory, a record", Taken::Kib(21130.5)),
    ];

    append(&path, &added).expect("the measures are added");

    let text = std::fs::read_to_string(&path).expect("the file reads");
    assert!(text.ends_with('\n'), "{text:?}");
    let value = |line: &str| serde_json::from_str::<Value>(line).expect("a line is JSON");
    let lines: Vec<Value> = text.lines().map(value).collect();
    assert_eq!(lines, added.each_ref().map(|added| value(&line(added))));
    assert_eq!(measures(&text), added);
}

#[test]
fn adding_measures_leaves_the_lines_there_byte_for_byte() {
    let folder = Folder::new();
    let before = recorded();
    let path = folder.write("measures.jsonl", &before);
    let added = [measure("a", us(2.0)), measure("b", us(3.0))];

    append(&path, &added[..1]).expect("the first is added");
    append(&path, &added[1..]).expect("the second is added");

    let after = std::fs::read_to_string(&path).expect("the file reads");
    let rest = after
        .strip_prefix(&before)
        .expect("the lines there are kept");
    assert_eq!(measures(rest), added);
}

#[test]
fn a_file_without_a_last_newline_gets_one_before_what_is_added() {
    let folder = Folder::new();
    let first = measure("a", us(2.0));
    let path = folder.write("measures.jsonl", &line(&first));
    let added = measure("b", us(3.0));

    append(&path, std::slice::from_ref(&added)).expect("the measure is added");

    let text = std::fs::read_to_string(&path).expect("the file reads");
    assert!(text.starts_with(&format!("{}\n", line(&first))), "{text:?}");
    assert_eq!(measures(&text), [first, added]);
}

#[test]
fn a_value_that_is_not_finite_is_refused_by_name_and_nothing_is_added() {
    let folder = Folder::new();
    let there = line(&measure("there", us(1.0)));
    let path = folder.write("measures.jsonl", &there);
    let absent = folder.0.join("absent.jsonl");
    for taken in [
        Taken::Us([f64::NAN, 2.0, 3.0]),
        Taken::Us([1.0, f64::NAN, 3.0]),
        Taken::Us([1.0, 2.0, f64::INFINITY]),
        Taken::Us([f64::NEG_INFINITY, 2.0, 3.0]),
        Taken::Kib(f64::NAN),
        Taken::Kib(f64::INFINITY),
    ] {
        let added = [measure("fine", us(2.0)), measure("broken", taken)];
        let error = append(&path, &added).expect_err("a value is not finite");
        let error = format!("{error:#}");
        assert!(error.contains("broken"), "{error:?} for {taken:?}");
        let text = std::fs::read_to_string(&path).expect("the file reads");
        assert_eq!(text, there, "{taken:?} touched the file");

        append(&absent, &added).expect_err("a value is not finite");
        assert!(!absent.exists(), "{taken:?} made a file");
    }
}

#[test]
fn the_slope_criterion_prints_is_read_in_microseconds_with_its_own_bounds() {
    let folder = Folder::new();
    folder.result(
        "a zone among 100k entities/100 put back in/new",
        "A zone among 100k entities/100 put back in",
        &estimates(
            [5814.0, 5828.0, 5847.0],
            Some([5809.341763542942, 5836.436037829766, 5871.375594603955]),
        ),
    );
    let results = read_results(&folder.0).expect("the result reads");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, "A zone among 100k entities/100 put back in");
    assert_us(
        results[0].1,
        [5.809341763542942, 5.836436037829766, 5.871375594603955],
    );
}

#[test]
fn a_result_whose_slope_is_null_or_absent_is_read_by_its_mean() {
    let folder = Folder::new();
    let null = estimates([1000.0, 2000.0, 4000.0], None);
    let mut absent = null.clone();
    absent.as_object_mut().expect("an object").remove("slope");
    folder.result("null/new", "null", &null);
    folder.result("absent/new", "absent", &absent);

    let results = read_results(&folder.0).expect("the results read");

    assert_eq!(results.len(), 2);
    for (_, taken) in results {
        assert_us(taken, [1.0, 2.0, 4.0]);
    }
}

#[test]
fn a_bench_named_memory_is_read_in_kib_out_of_bytes() {
    let folder = Folder::new();
    let bytes = estimates([1024.0, 2048.0, 4096.0], None);
    folder.result("memory, a record/new", "Memory, a record", &bytes);
    folder.result("memory of a record/new", "Memory of a record", &bytes);

    let results = read_results(&folder.0).expect("the results read");

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].0, "Memory of a record");
    assert_us(results[0].1, [1.024, 2.048, 4.096]);
    assert_eq!(results[1], ("Memory, a record".to_owned(), Taken::Kib(2.0)));
}

#[test]
fn results_at_any_depth_are_sorted_by_name() {
    let folder = Folder::new();
    let any = estimates([1.0, 2.0, 3.0], None);
    folder.result("1/new", "d alone", &any);
    folder.result("2/x/new", "c group/x", &any);
    folder.result("3/y/10/new", "b group/y/10", &any);
    folder.result("4/new", "a alone", &any);
    folder.write("report/index.html", "<html></html>");
    folder.write("1/report/index.html", "<html></html>");

    let results = read_results(&folder.0).expect("the results read");

    let names: Vec<&str> = results.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["a alone", "b group/y/10", "c group/x", "d alone"]);
}

#[test]
fn the_run_before_and_its_change_are_not_results() {
    let folder = Folder::new();
    folder.result("a/new", "a", &estimates([1000.0, 2000.0, 3000.0], None));
    folder.result("a/base", "a", &estimates([7000.0, 8000.0, 9000.0], None));
    folder.write("a/change/estimates.json", "not JSON");
    folder.result("b/base", "b", &estimates([7000.0, 8000.0, 9000.0], None));

    let results = read_results(&folder.0).expect("the result reads");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, "a");
    assert_us(results[0].1, [1.0, 2.0, 3.0]);
}

#[test]
fn a_bench_named_new_is_read_beside_a_bench_named_as_its_group() {
    let folder = Folder::new();
    folder.result("zone/new", "Zone", &estimates([1.0, 2.0, 3.0], None));
    folder.result(
        "zone/new/new",
        "Zone/new",
        &estimates([4.0, 5.0, 6.0], None),
    );

    let results = read_results(&folder.0).expect("the results read");

    let names: Vec<&str> = results.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Zone", "Zone/new"]);
}

#[test]
fn a_result_that_does_not_read_is_an_error_naming_its_file() {
    let good = estimates([1.0, 2.0, 3.0], None).to_string();
    let named = benchmark("broken");
    let without_name = r#"{"group_id":"broken"}"#;
    let without_estimate = r#"{"median":{"point_estimate":1.0}}"#;
    let cases = [
        ("benchmark.json", Some("{"), Some(good.as_str())),
        ("benchmark.json", Some(without_name), Some(good.as_str())),
        ("estimates.json", Some(named.as_str()), Some("{")),
        (
            "estimates.json",
            Some(named.as_str()),
            Some(without_estimate),
        ),
        ("estimates.json", Some(named.as_str()), None),
    ];
    for (at_fault, benchmark, estimates) in cases {
        let folder = Folder::new();
        folder.result(
            "fine/new",
            "fine",
            &json!({ "mean": estimate([1.0, 2.0, 3.0]) }),
        );
        for (file, text) in [("benchmark.json", benchmark), ("estimates.json", estimates)] {
            if let Some(text) = text {
                folder.write(&format!("broken/new/{file}"), text);
            }
        }
        let error = read_results(&folder.0).expect_err("a result does not read");
        let error = format!("{error:#}");
        assert!(
            error.contains("broken") && error.contains(at_fault),
            "{error:?} does not name broken/new/{at_fault}"
        );
    }
}

#[test]
fn a_folder_without_a_result_is_an_error() {
    let folder = Folder::new();
    read_results(&folder.0).expect_err("the folder is empty");
    read_results(&folder.0.join("absent")).expect_err("the folder is absent");
    folder.result("a/base", "a", &estimates([1.0, 2.0, 3.0], None));
    read_results(&folder.0).expect_err("the folder holds no last run");
}

#[test]
fn a_change_s_ratio_is_its_middle_now_over_its_middle_before() {
    let time = change(Taken::Us([1.0, 4.0, 5.0]), Taken::Us([9.0, 10.0, 90.0]));
    assert_eq!(time.ratio(), 2.5);
    assert_eq!(change(Taken::Kib(8.0), Taken::Kib(2.0)).ratio(), 0.25);
}

#[test]
fn a_bench_beyond_the_noise_and_five_percent_is_slower_or_faster() {
    assert_verdict(us(100.0), us(110.0), Verdict::Slower);
    assert_verdict(us(100.0), us(90.0), Verdict::Faster);
    assert_verdict(Taken::Kib(100.0), Taken::Kib(106.0), Verdict::Slower);
    assert_verdict(Taken::Kib(100.0), Taken::Kib(94.0), Verdict::Faster);
}

#[test]
fn a_bench_whose_bounds_meet_the_former_ones_is_the_same() {
    let before = Taken::Us([90.0, 100.0, 110.0]);
    for now in [
        Taken::Us([110.0, 116.0, 120.0]),
        Taken::Us([80.0, 85.0, 90.0]),
        Taken::Us([50.0, 119.0, 200.0]),
    ] {
        assert_verdict(before, now, Verdict::Same);
    }
}

#[test]
fn a_bench_within_five_percent_is_the_same_however_narrow_its_bounds() {
    for now in [105.0, 104.0, 100.0, 96.0] {
        assert_verdict(Taken::Us([100.0; 3]), Taken::Us([now; 3]), Verdict::Same);
        assert_verdict(Taken::Kib(100.0), Taken::Kib(now), Verdict::Same);
    }
}

#[test]
fn a_bench_that_took_nothing_and_takes_something_is_slower() {
    let nothing = Taken::Us([0.0; 3]);
    assert_verdict(nothing, Taken::Us([1.0, 2.0, 3.0]), Verdict::Slower);
    assert_verdict(Taken::Kib(0.0), Taken::Kib(4.0), Verdict::Slower);
    assert_verdict(nothing, nothing, Verdict::Same);
    assert_verdict(Taken::Kib(0.0), Taken::Kib(0.0), Verdict::Same);
}

#[test]
fn a_nan_is_no_change() {
    let nan = f64::NAN;
    for now in [
        Taken::Us([nan; 3]),
        Taken::Us([nan, 200.0, 210.0]),
        Taken::Us([190.0, nan, 210.0]),
    ] {
        assert_verdict(Taken::Us([100.0; 3]), now, Verdict::Same);
    }
    assert_verdict(Taken::Kib(100.0), Taken::Kib(nan), Verdict::Same);
    assert_verdict(Taken::Kib(nan), Taken::Kib(nan), Verdict::Same);
}

#[test]
fn a_filter_is_anchored_around_all_its_names() {
    assert_eq!(exactly(&["a"]), "^(?:a)$");
    assert_eq!(exactly(&["a", "b c, 10k/d"]), "^(?:a|b c, 10k/d)$");
}

#[test]
fn a_filter_escapes_what_a_regex_would_read_otherwise() {
    assert_eq!(
        exactly(&["Set RigidBody.mass"]),
        r"^(?:Set RigidBody\.mass)$"
    );
    let odd = [
        "ECS Queries/Transversal Join (Spatial & Render)",
        "a|b",
        r"c\d",
        "e+f*g?",
        "[h]{2}",
        "^i$",
        "j-k #1 ~ é",
    ];
    assert_eq!(names_matched(&exactly(&odd)), odd);
}

#[test]
fn the_processor_is_named_out_of_the_windows_registry() {
    let text = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\r\n    \
                ProcessorNameString    REG_SZ    AMD Ryzen 7 5800X 8-Core Processor             \r\n\r\n";
    let name = cpu_name(text).expect("a name");
    assert_eq!(name, "AMD Ryzen 7 5800X 8-Core Processor");
}

#[test]
fn the_processor_is_named_out_of_linux_s_cpuinfo() {
    let core = "vendor_id\t: GenuineIntel\n\
                cpu family\t: 6\n\
                model\t\t: 60\n\
                model name\t: Intel(R) Core(TM) i7-4770 CPU @   3.40GHz\n\
                stepping\t: 3\n";
    let text = format!("processor\t: 0\n{core}\nprocessor\t: 1\n{core}\n");
    let name = cpu_name(&text).expect("a name");
    assert_eq!(name, "Intel(R) Core(TM) i7-4770 CPU @ 3.40GHz");
}

#[test]
fn the_processor_is_named_by_the_bare_line_of_macos() {
    assert_eq!(cpu_name("Apple M3 Pro\n").as_deref(), Some("Apple M3 Pro"));
    assert_eq!(
        cpu_name("  Apple \t M3  Pro ").as_deref(),
        Some("Apple M3 Pro")
    );
}

#[test]
fn a_text_without_a_processor_s_name_gives_none() {
    let cpuinfo_of_an_arm = "processor\t: 0\nBogoMIPS\t: 108.00\nCPU part\t: 0xd0b\n";
    for text in ["", " \r\n\t\n", cpuinfo_of_an_arm] {
        assert_eq!(cpu_name(text), None, "{text:?}");
    }
}

#[test]
fn a_time_is_dated_by_its_utc_day() {
    for (seconds, date) in [
        (0, "1970-01-01"),
        (86_399, "1970-01-01"),
        (86_400, "1970-01-02"),
        (946_684_799, "1999-12-31"),
        (951_825_600, "2000-02-29"),
        (951_868_800, "2000-03-01"),
        (1_677_628_800, "2023-03-01"),
        (1_709_251_199, "2024-02-29"),
        (1_798_761_599, "2026-12-31"),
        (1_798_761_600, "2027-01-01"),
        (4_107_542_399, "2100-02-28"),
        (4_107_542_400, "2100-03-01"),
    ] {
        assert_eq!(date_of(seconds), date, "{seconds}");
    }
}

#[test]
fn a_change_is_recorded_under_what_it_does_never_under_the_number_of_a_step() {
    for nothing in ["", "  ", "9c", "step 9c"] {
        let refused = change_name(nothing).expect_err("it says nothing once the plan is gone");
        assert!(refused.to_string().contains("subject of its commit"));
    }
    let named = change_name(" perf(data): a level opens faster\n").expect("a subject");
    assert_eq!(named, "perf(data): a level opens faster");
}

#[test]
fn every_recorded_measure_says_what_its_change_is() {
    for line in recorded().lines() {
        change_name(&by_hand(line).change).expect("a name that outlives its plan");
    }
}
