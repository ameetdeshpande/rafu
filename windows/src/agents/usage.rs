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

pub(super) fn summary(ui: &mut Ui, rows: &[Session], query: &str) {
    let (mut count, mut measured, mut sampled, mut total) = (0, 0, 0, 0u64);
    let mut models = BTreeMap::<&str, u64>::new();
    for row in rows.iter().filter(|row| matches(row, query)) {
        count += 1;
        let d = &row.transcript;
        sampled += usize::from(d.partial);
        if let Some(tokens) = d.tokens {
            measured += 1;
            total = total.saturating_add(tokens);
            let model = if d.model.is_empty() {
                "Unknown"
            } else {
                d.model.as_str()
            };
            let group = models.entry(model).or_default();
            *group = group.saturating_add(tokens);
        }
    }
    if measured == 0 {
        ui.heading("No recorded token counts");
    } else {
        ui.heading(format!("{total} recorded tokens"));
    }
    ui.label(format!(
        "Counts available for {measured} of {count} matching sessions."
    ));
    if sampled > 0 {
        ui.colored_label(
            accent_color(),
            format!("{sampled} large sessions sampled. Totals may be incomplete."),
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
}
