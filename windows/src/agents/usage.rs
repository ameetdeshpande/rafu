//! Read-only, local metrics. OpenCode costs are rolled up inside SQLite so
//! message bodies, prompts, account details and tool results never enter the UI.
use super::*;
use rusqlite::{Connection, OpenFlags};

#[derive(Default, Debug)]
struct Metrics {
    dollars: [f64; 3],
    records: u64,
}

#[derive(Default)]
struct Report {
    regular: Metrics,
    go: Metrics,
}

fn cost_report(db: &Path, root: &Path, now: i64) -> Result<Report, &'static str> {
    if !local_path(db)
        || !db.symlink_metadata().is_ok_and(|m| m.is_file())
        || !trusted_file(db, root)
    {
        return Err(
            "No local OpenCode database outside this workspace. Start OpenCode to create its database.",
        );
    }
    let uri = file_uri(db).ok_or("Choose a local OpenCode database.")?;
    let conn = Connection::open_with_flags(
        format!("{uri}?immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| "Cannot open OpenCode's local database.")?;
    const ERROR: &str = "Cannot read this OpenCode database format.";
    conn.pragma_update(None, "trusted_schema", false)
        .map_err(|_| ERROR)?;
    let parts = conn.table_exists(None, "part").map_err(|_| ERROR)?;
    // Some versions duplicate step costs on the parent message. Prefer the
    // step records (with their own timestamps) and use the parent only when
    // there are no metered steps.
    let source = if parts {
        "SELECT m.go,
                CASE WHEN p.message_id IS NULL THEN m.ts ELSE coalesce(json_extract(p.data,'$.time.created'),p.time_created,m.ts) END AS ts,
                CASE WHEN p.message_id IS NULL THEN m.cost ELSE json_extract(p.data,'$.cost') END AS cost
         FROM messages m LEFT JOIN part p ON p.message_id=m.id
           AND json_valid(p.data)
           AND json_extract(p.data,'$.type')='step-finish'
           AND json_type(p.data,'$.cost') IN ('integer','real')"
    } else {
        "SELECT go,ts,cost FROM messages"
    };
    let sql=format!("WITH messages AS (
        SELECT id, json_extract(data,'$.providerID')='opencode-go' AS go,
            coalesce(json_extract(data,'$.time.created'),time_created) AS ts,
            CASE WHEN json_type(data,'$.cost') IN ('integer','real') THEN json_extract(data,'$.cost') END AS cost
        FROM message
        WHERE json_valid(data)
          AND json_extract(data,'$.role')='assistant'
          AND time_created >= ?1 - 2678400000
    ), metrics AS ({source})
    SELECT go, count(*), total(cost) FILTER (WHERE ts>=?1-18000000),
        total(cost) FILTER (WHERE ts>=?1-604800000),total(cost)
    FROM metrics
    WHERE go IS NOT NULL AND cost>=0 AND cost<1e9 AND ts BETWEEN ?1-2592000000 AND ?1
    GROUP BY go");
    let mut query = conn.prepare(&sql).map_err(|_| ERROR)?;
    let mut rows = query.query([now]).map_err(|_| ERROR)?;
    let mut result = Report::default();
    while let Some(row) = rows.next().map_err(|_| ERROR)? {
        let output = if row.get::<_, bool>(0).map_err(|_| ERROR)? {
            &mut result.go
        } else {
            &mut result.regular
        };
        output.records = row.get(1).map_err(|_| ERROR)?;
        for (i, dollars) in output.dollars.iter_mut().enumerate() {
            *dollars = row.get(i + 2).map_err(|_| ERROR)?;
        }
    }
    Ok(result)
}

#[derive(Default)]
pub(super) struct OpenCode {
    task: Option<mpsc::Receiver<Result<Report, &'static str>>>,
    result: Option<Result<Report, &'static str>>,
}

impl OpenCode {
    pub(super) fn show(&mut self, ui: &mut Ui, root: &Path) {
        ui.label(
            "Costs across all local OpenCode projects. Only numeric totals leave the SQLite query.",
        );
        if ui
            .add_enabled(self.task.is_none(), egui::Button::new("Read local costs"))
            .clicked()
        {
            let folder = env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| Some(home()?.join(".local/share")));
            let Some(folder) = folder else {
                self.result = Some(Err("Cannot find the account data folder."));
                return;
            };
            let db = folder.join("opencode/opencode.db");
            let ctx = ui.ctx().clone();
            let root = root.to_owned();
            let (send, rx) = mpsc::channel();
            self.task = Some(rx);
            self.result = None;
            std::thread::spawn(move || {
                let now = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64;
                let _ = send.send(cost_report(&db, &root, now));
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.task {
            match rx.try_recv() {
                Ok(result) => self.result = Some(result),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return;
                }
                Err(_) => self.result = Some(Err("OpenCode usage check stopped.")),
            }
            self.task = None;
        }
        match self.result.as_ref() {
            None => {}
            Some(Err(error)) => {
                ui.colored_label(accent_color(), *error);
            }
            Some(Ok(report)) => {
                egui::Grid::new("opencode costs")
                    .striped(true)
                    .show(ui, |ui| {
                        for label in ["Provider", "Last 5h", "Last 7d", "Last 30d"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for (label, metrics) in
                            [("OpenCode", &report.regular), ("OpenCode Go", &report.go)]
                        {
                            ui.label(label);
                            for amount in metrics.dollars {
                                if metrics.records == 0 {
                                    ui.colored_label(secondary_color(), "—");
                                } else {
                                    ui.colored_label(success_color(), format!("${amount:.2}"));
                                }
                            }
                            ui.end_row();
                        }
                    });
                ui.small("Rolling windows based on locally recorded USD costs. A dash means no records in 30 days. Recent activity may be absent until OpenCode updates its database.");
            }
        }
    }
}

pub(super) fn matches(session: &Session, query: &str) -> bool {
    let d = &session.transcript;
    query.is_empty()
        || [&d.name, &d.time, &d.model]
            .iter()
            .any(|s| s.to_lowercase().contains(query))
}

// The bundled SQLite date parser understands ISO 8601 timezone offsets. Reuse
// a worker-local in-memory connection. Never guess the zone for bare dates.
pub(super) fn timestamp(raw: &str) -> String {
    if raw.len() < 10 || raw.len() > 48 || !raw.is_ascii() || raw.as_bytes()[4] != b'-' {
        return String::new();
    }
    let zoned = raw.ends_with(['Z', 'z']) || raw.get(10..).is_some_and(|s| s.contains(['+', '-']));
    thread_local! {
        static CLOCK: Option<Connection> = Connection::open_in_memory().ok();
    }
    let stamp = CLOCK.with(|clock| {
        clock
            .as_ref()?
            .query_row("SELECT datetime(?1)", [raw], |row| row.get::<_, String>(0))
            .ok()
    });
    match stamp {
        Some(value) if zoned => format!("{value} UTC"),
        Some(value) => format!("{value} (zone unknown)"),
        None => String::new(),
    }
}

pub(super) fn sort(rows: &mut [Session]) {
    rows.sort_by(|a, b| b.transcript.time.cmp(&a.transcript.time));
}

/// Claude can write the same assistant message once per content part. Keep
/// only one set of counters per ID. A later complete part can fill a gap.
#[derive(Default)]
pub(super) struct ClaudeCounts {
    messages: BTreeMap<String, [Option<u64>; 4]>,
    incomplete: bool,
}

impl ClaudeCounts {
    pub(super) fn record(&mut self, msg: &Value) {
        let Some(id) = msg["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256)
        else {
            self.incomplete = true;
            return;
        };
        let fields = self.messages.entry(id.into()).or_default();
        for (slot, key) in fields.iter_mut().zip([
            "input_tokens",
            "output_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
        ]) {
            if let Some(value) = msg["usage"][key].as_u64() {
                *slot = Some(value);
            } else if !msg["usage"][key].is_null() {
                self.incomplete = true;
            }
        }
    }

    pub(super) fn finish(self, data: &mut Transcript) {
        data.usage_partial |= self.incomplete;
        for fields in self.messages.into_values() {
            data.usage_partial |= fields[0].is_none() || fields[1].is_none();
            for value in fields.into_iter().flatten() {
                let Some(next) = data.tokens.unwrap_or_default().checked_add(value) else {
                    data.usage_partial = true;
                    data.tokens = None;
                    return;
                };
                data.tokens = Some(next);
            }
        }
    }
}

pub(super) fn description(data: &Transcript) -> String {
    let count = data
        .tokens
        .map_or_else(|| "Count unknown".into(), |n| format!("{n} tokens"));
    if data.partial {
        format!("{count} · partial scan")
    } else if data.usage_partial {
        format!("{count} · incomplete records")
    } else {
        count
    }
}

#[derive(Default)]
struct Totals<'a> {
    count: usize,
    measured: usize,
    sampled: usize,
    total: u128,
    models: BTreeMap<&'a str, u128>,
}

fn totals<'a>(rows: &'a [Session], query: &str) -> Totals<'a> {
    let mut sums = Totals::default();
    for row in rows.iter().filter(|row| matches(row, query)) {
        sums.count += 1;
        let d = &row.transcript;
        sums.sampled += usize::from(d.partial || d.usage_partial);
        if let Some(tokens) = d.tokens {
            sums.measured += 1;
            sums.total += u128::from(tokens);
            let model = if d.model.is_empty() {
                "Unknown"
            } else {
                &d.model
            };
            *sums.models.entry(model).or_default() += u128::from(tokens);
        }
    }
    sums
}

pub(super) fn summary(ui: &mut Ui, rows: &[Session], query: &str) {
    let Totals {
        count,
        measured,
        sampled,
        total,
        models,
    } = totals(rows, query);
    if measured == 0 {
        ui.heading("No recorded token counts");
    } else if sampled > 0 || measured < count {
        ui.heading(format!("{total} recorded tokens · partial total"));
    } else {
        ui.heading(format!("{total} recorded tokens"));
    }
    ui.label(format!(
        "Counts available for {measured} of {count} matching sessions."
    ));
    if sampled > 0 {
        ui.colored_label(
            accent_color(),
            format!("{sampled} sessions have partial scans or incomplete records."),
        );
    }
    if !models.is_empty() {
        ui.collapsing("Usage by last recorded model",|ui|{
            ui.small("Each session is grouped by its last recorded model, including sessions that switched models.");
            for (model,tokens) in models{
                ui.horizontal_wrapped(|ui|{
                    ui.monospace(model);
                    let share=if total==0{0.0}else{tokens as f32 / total as f32};
                    ui.add(egui::ProgressBar::new(share).desired_width(155.).fill(info_color()).text(format!("{tokens} tokens")));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opencode_read_only_groups_rolling_costs_and_never_double_counts() {
        let fixture = super::super::tests::Fixture::new("opencode");
        let root = fixture.dir("work");
        let db = fixture.dir("account").join("opencode.db");
        let now = 100 * 86_400_000_i64;
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("CREATE TABLE message(id,time_created,data); CREATE TABLE part(message_id,time_created,data);").unwrap();
            for (id, age, go, cost) in [
                (1, 0, false, 10.),
                (2, 2, true, 1.25),
                (3, 12, false, 1.),
                (4, 31, true, 100.),
            ] {
                let record = serde_json::json!({"providerID":if go{"opencode-go"}else{"other"},"cost":cost,"role":"assistant"});
                conn.execute(
                    "INSERT INTO message VALUES(?1,?2,?3)",
                    rusqlite::params![id, now - age * 86_400_000_i64, record.to_string()],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO part VALUES(1,?1,?2)",
                rusqlite::params![now, r#"{"type":"step-finish","cost":0.5}"#],
            )
            .unwrap();
        }
        let result = cost_report(&db, &root, now).unwrap();
        assert_eq!(result.regular.dollars, [0.5, 0.5, 1.5]);
        assert_eq!(result.go.dollars, [0., 1.25, 1.25]);
        assert!(cost_report(&db, db.parent().unwrap(), now).is_err());
        assert_eq!(fs::read_dir(db.parent().unwrap()).unwrap().count(), 1);
    }
    #[test]
    fn claude_middle_records_refresh_and_resume_are_counted_once() {
        use serde_json::json;
        let fixture = super::super::tests::Fixture::new("middle");
        let root = fixture.dir("Local QA Ω");
        let folder = fixture.dir("History");
        let turn = |id: &str, n: u64| {
            json!({"type":"assistant","message":{"id":id,"usage":{"input_tokens":100,"cache_creation_input_tokens":n-300,"cache_read_input_tokens":150,"output_tokens":50}}}).to_string()
        };
        let session = |name: &str, turns: &[u64]| {
            let mut text =
                json!({"type":"user","cwd":root,"sessionId":name,"message":{"content":name}})
                    .to_string();
            text.push('\n');
            text.push_str(&" ".repeat(207_000 - text.len() - 1));
            text.push('\n');
            for (index, &n) in turns.iter().enumerate() {
                for _ in 0..2 {
                    text.push_str(&turn(&format!("case{index}"), n));
                    text.push('\n');
                }
            }
            text.push_str(&" ".repeat(323_000 - text.len() - 1));
            text.push('\n');
            assert_eq!(text.len(), 323_000);
            fs::write(folder.join(format!("{name}.jsonl")), text).unwrap();
        };
        session("Builder", &[38_996]);
        session("Reviewer", &[38_954]);
        let first = scan(&folder, Tool::Claude, &root);
        assert_eq!(totals(&first.results, "").total, 77_950);
        let resumed = folder.join("Reviewer.jsonl");
        use std::io::Write;
        let mut append = fs::OpenOptions::new().append(true).open(resumed).unwrap();
        writeln!(append, "{}", turn("next", 39_005)).unwrap();
        drop(append);
        for _ in 0..2 {
            let index = scan(&folder, Tool::Claude, &root);
            let sums = totals(&index.results, "");
            assert_eq!(
                (sums.total, sums.count, sums.measured, sums.sampled),
                (116_955, 2, 2, 0)
            );
            assert_eq!(totals(&index.results, "builder").total, 38_996);
            assert_eq!(totals(&index.results, "reviewer").total, 77_959);
        }

        // The second pair reproduces the four-session Windows report.
        // Local IDs repeat across files and updates within each file.
        session("Builder2", &[39_234, 39_000, 39_000, 39_000, 41_972]);
        session("Reviewer2", &[38_976, 39_000, 39_761]);
        for _ in 0..2 {
            let index = scan(&folder, Tool::Claude, &root);
            let sums = totals(&index.results, "");
            assert_eq!(
                (sums.total, sums.count, sums.measured, sums.sampled),
                (432_898, 4, 4, 0)
            );
            assert_eq!(totals(&index.results, "builder2").total, 198_206);
            assert_eq!(totals(&index.results, "reviewer2").total, 117_737);
        }
    }

    #[test]
    fn unknown_partial_and_zero_are_distinct() {
        let mut data = Transcript::default();
        assert_eq!(description(&data), "Count unknown");
        let mut records = ClaudeCounts::default();
        records.record(&serde_json::json!({"id":"first"}));
        records.record(
            &serde_json::json!({"id":"first","usage":{"input_tokens":0,"output_tokens":0}}),
        );
        records.finish(&mut data);
        assert_eq!(description(&data), "0 tokens");
        data.partial = true;
        assert_eq!(description(&data), "0 tokens · partial scan");
        let mut missing = ClaudeCounts::default();
        missing.record(&serde_json::json!({"id":"missing"}));
        let mut unknown = Transcript::default();
        missing.finish(&mut unknown);
        assert_eq!(description(&unknown), "Count unknown · incomplete records");
        let rows = [data, unknown].map(|transcript| Session {
            path: PathBuf::new(),
            transcript,
        });
        let sums = totals(&rows, "");
        assert_eq!(
            (sums.total, sums.count, sums.measured, sums.sampled),
            (0, 2, 1, 2)
        );
    }

    #[test]
    fn utc_dates_sort_and_filter_across_offsets_and_midnight() {
        let mut sessions=["2026-12-31T00:04:00+05:30","2026-12-30T23:59:00-05:00","2026-12-30T23:58:00.001Z"].map(|time| {
            let entry=serde_json::json!({"type":"user","sessionId":"test","cwd":"synthetic","timestamp":time});
            Session { path:PathBuf::new(), transcript:parse_history(Tool::Claude,entry.to_string().as_bytes()).unwrap() }
        });
        sort(&mut sessions);
        assert_eq!(sessions[0].transcript.time, "2026-12-31 04:59:00 UTC");
        assert_eq!(sessions[1].transcript.time, "2026-12-30 23:58:00 UTC");
        assert_eq!(sessions[2].transcript.time, "2026-12-30 18:34:00 UTC");
        assert_eq!(totals(&sessions, "2026-12-31").count, 1);
        assert_eq!(totals(&sessions, "2026-12-30").count, 2);
        assert!(timestamp("2026-12-30T00:02:00").ends_with("(zone unknown)"));
        assert!(timestamp("broken").is_empty());
    }
}
