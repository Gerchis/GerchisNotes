//! Tareas recursivas: se repiten cada día, cada semana o cada mes.
//!
//! Cada tarea recursiva tiene una regla en `recurrences`, en árbol como las tareas, y sus
//! copias (la original incluida) la enlazan con `tasks.recurrence_id`. La regla guarda:
//!
//! - `text`: el de la última edición de cualquiera de sus copias; las nuevas salen con él. No
//!   lleva el tiempo transcurrido de un temporizador (`tags::identity`): empiezan de cero.
//! - `frequency` y `anchor`, la fecha de la tarea sobre la que se activó: semanal, el mismo
//!   día de la semana; mensual, el mismo día del mes, o el último si el mes es más corto.
//! - `explicit`: se hizo recursiva ella (o su madre al hacerla recursiva). Una madre que solo
//!   lo es para alojar a una hija (`explicit = 0`) toma la frecuencia de esa hija para
//!   mostrarla, pero se crea solo cuando toca a alguna de sus hijas, y deja de ser recursiva
//!   cuando ya no le queda ninguna.
//! - `last_date`: el último día en que se creó o encontró su copia. Así, una copia eliminada
//!   no vuelve a aparecer ese día: eliminar no cancela la repetición.
//!
//! Las copias solo se crean para hoy (`generate`), al abrir la aplicación o al cambiar de
//! día: los días en que no estuvo abierta no se rellenan. Una madre se crea en sus días y en
//! los de cualquiera de sus hijas recursivas; cada hija, solo en los suyos.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::{
    tags::{self, Tags},
    tasks::{MoveError, next_position, same_text},
};

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
}

impl Frequency {
    pub fn as_str(self) -> &'static str {
        match self {
            Frequency::Daily => "daily",
            Frequency::Weekly => "weekly",
            Frequency::Monthly => "monthly",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "daily" => Some(Frequency::Daily),
            "weekly" => Some(Frequency::Weekly),
            "monthly" => Some(Frequency::Monthly),
            _ => None,
        }
    }
}

/// Si a una regla de `frequency` activada el día `anchor` le toca el día `day`.
fn is_due(frequency: Frequency, anchor: NaiveDate, day: NaiveDate) -> bool {
    day >= anchor
        && match frequency {
            Frequency::Daily => true,
            Frequency::Weekly => day.weekday() == anchor.weekday(),
            Frequency::Monthly => day.day() == anchor.day().min(days_in_month(day)),
        }
}

fn days_in_month(day: NaiveDate) -> u32 {
    let (year, month) = if day.month() == 12 { (day.year() + 1, 1) } else { (day.year(), day.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1)
        .and_then(|first| first.pred_opt())
        .map_or(31, |last| last.day())
}

fn parse_date(date: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

/// Regla de la tarea y su frecuencia, si es recursiva (para los eventos de los hooks).
pub(crate) fn rule_of_task(conn: &Connection, task: i64) -> rusqlite::Result<Option<(i64, String)>> {
    conn.query_row(
        "SELECT r.id, r.frequency FROM tasks t JOIN recurrences r ON r.id = t.recurrence_id WHERE t.id = ?1",
        [task],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Frecuencia de la regla y su copia de `today`, si la hay; `None` si la regla no existe.
pub(crate) fn rule_summary(conn: &Connection, rule: i64, today: &str) -> rusqlite::Result<Option<(String, Option<i64>)>> {
    let Some(frequency) = conn
        .query_row("SELECT frequency FROM recurrences WHERE id = ?1", [rule], |r| r.get::<_, String>(0))
        .optional()?
    else {
        return Ok(None);
    };
    let task = conn
        .query_row("SELECT id FROM tasks WHERE recurrence_id = ?1 AND date = ?2 LIMIT 1", params![rule, today], |r| r.get(0))
        .optional()?;
    Ok(Some((frequency, task)))
}

/// Regla de la tarea, si es recursiva.
fn rule_of(conn: &Connection, task: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT r.id FROM tasks t JOIN recurrences r ON r.id = t.recurrence_id WHERE t.id = ?1",
        [task],
        |r| r.get(0),
    )
    .optional()
}

/// Crea la regla de la tarea, hija de la regla `parent`, y la enlaza.
fn create_rule(
    tx: &Transaction,
    task: i64,
    parent: Option<i64>,
    frequency: Frequency,
    explicit: bool,
) -> rusqlite::Result<i64> {
    let text: String = tx.query_row("SELECT text FROM tasks WHERE id = ?1", [task], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO recurrences (parent_id, text, frequency, explicit, anchor, position, last_date)
         SELECT ?2, ?5, ?3, ?4, date, position, date FROM tasks WHERE id = ?1",
        params![task, parent, frequency.as_str(), explicit, tags::identity(&text)],
    )?;
    let rule = tx.last_insert_rowid();
    tx.execute("UPDATE tasks SET recurrence_id = ?2 WHERE id = ?1", [task, rule])?;
    Ok(rule)
}

/// Hace recursiva la tarea con `frequency`, junto con sus descendientes de ahora y sus
/// antecesoras (estas, solo para alojarla, salvo que ya lo fueran), y crea las copias de
/// hoy (`today`) si les toca. Si ya era recursiva, no hace nada.
pub fn set(conn: &mut Connection, task: i64, frequency: Frequency, today: &str) -> Result<(), MoveError> {
    let tx = conn.transaction()?;
    set_in(&tx, task, frequency, today)?;
    tx.commit()?;
    Ok(())
}

/// Como `set`, dentro de una transacción que ya está abierta.
pub fn set_in(tx: &Transaction, task: i64, frequency: Frequency, today: &str) -> Result<(), MoveError> {
    let parent: Option<i64> = tx
        .query_row("SELECT parent_id FROM tasks WHERE id = ?1", [task], |r| r.get(0))
        .optional()?
        .ok_or(MoveError::NotFound)?;
    if rule_of(tx, task)?.is_some() {
        return Ok(());
    }
    let mut ancestors = Vec::new();
    let mut next = parent;
    while let Some(id) = next {
        ancestors.push(id);
        next = tx
            .query_row("SELECT parent_id FROM tasks WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .flatten();
    }
    let mut parent_rule = None;
    for &id in ancestors.iter().rev() {
        parent_rule = Some(match rule_of(tx, id)? {
            Some(rule) => rule,
            None => create_rule(tx, id, parent_rule, frequency, false)?,
        });
    }
    let rule = create_rule(tx, task, parent_rule, frequency, true)?;
    adopt_children(tx, task, rule, frequency)?;
    generate_in(tx, today)?;
    Ok(())
}

/// `parent` es una madre que se acaba de crear para la tarea recursiva `child`: pasa a ser
/// recursiva solo para alojarla (`explicit = 0`), con la frecuencia de la hija para mostrarla.
/// Al mover después la hija dentro, su regla cuelga de esta (`follow_move`). Si la hija no
/// es recursiva, no hace nada.
pub fn host_for(tx: &Transaction, parent: i64, child: i64) -> rusqlite::Result<()> {
    let frequency: Option<String> = tx
        .query_row(
            "SELECT r.frequency FROM tasks t JOIN recurrences r ON r.id = t.recurrence_id WHERE t.id = ?1",
            [child],
            |r| r.get(0),
        )
        .optional()?;
    let Some(frequency) = frequency.as_deref().and_then(Frequency::parse) else { return Ok(()) };
    if rule_of(tx, parent)?.is_none() {
        create_rule(tx, parent, None, frequency, false)?;
    }
    Ok(())
}

/// Hace recursivas las descendientes de la tarea, con su misma frecuencia. Las que ya lo
/// eran (porque se movieron dentro después) conservan la suya y pasan a colgar de `rule`.
fn adopt_children(tx: &Transaction, task: i64, rule: i64, frequency: Frequency) -> rusqlite::Result<()> {
    let children: Vec<i64> = tx
        .prepare("SELECT id FROM tasks WHERE parent_id = ?1 ORDER BY position, id")?
        .query_map([task], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for child in children {
        let child_rule = match rule_of(tx, child)? {
            Some(existing) => {
                tx.execute("UPDATE recurrences SET parent_id = ?2 WHERE id = ?1", [existing, rule])?;
                existing
            }
            None => create_rule(tx, child, Some(rule), frequency, true)?,
        };
        adopt_children(tx, child, child_rule, frequency)?;
    }
    Ok(())
}

/// Cancela la repetición de la tarea y de todas sus descendientes recursivas. Las copias
/// que ya existen se quedan como tareas normales. Las madres que solo eran recursivas para
/// alojarla dejan de serlo si no les queda ninguna otra hija recursiva.
pub fn cancel(conn: &mut Connection, task: i64) -> Result<(), MoveError> {
    let tx = conn.transaction()?;
    let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM tasks WHERE id = ?1)", [task], |r| r.get(0))?;
    if !exists {
        return Err(MoveError::NotFound);
    }
    let Some(rule) = rule_of(&tx, task)? else { return Ok(()) };
    cancel_in(&tx, rule)?;
    tx.commit()?;
    Ok(())
}

/// Como `cancel`, a partir de la regla (las tareas previstas de `preview` solo tienen esta).
pub fn cancel_rule(conn: &mut Connection, rule: i64) -> Result<(), MoveError> {
    let tx = conn.transaction()?;
    let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM recurrences WHERE id = ?1)", [rule], |r| r.get(0))?;
    if !exists {
        return Err(MoveError::NotFound);
    }
    cancel_in(&tx, rule)?;
    tx.commit()?;
    Ok(())
}

fn cancel_in(tx: &Transaction, rule: i64) -> rusqlite::Result<()> {
    let parent: Option<i64> = tx.query_row("SELECT parent_id FROM recurrences WHERE id = ?1", [rule], |r| r.get(0))?;
    remove_rules(tx, rule)?;
    prune(tx, parent)
}

/// Borra la regla y las de sus descendientes, y desenlaza sus copias.
fn remove_rules(tx: &Transaction, rule: i64) -> rusqlite::Result<()> {
    const SUB: &str = "WITH RECURSIVE sub(id) AS (
        SELECT ?1 UNION ALL SELECT r.id FROM recurrences r JOIN sub ON r.parent_id = sub.id
    )";
    tx.execute(&format!("{SUB} UPDATE tasks SET recurrence_id = NULL WHERE recurrence_id IN sub"), [rule])?;
    tx.execute(&format!("{SUB} DELETE FROM recurrences WHERE id IN sub"), [rule])?;
    Ok(())
}

/// Sube desde `rule` quitando las reglas que solo alojaban hijas y se han quedado sin ninguna.
fn prune(tx: &Transaction, mut rule: Option<i64>) -> rusqlite::Result<()> {
    while let Some(id) = rule {
        let Some((explicit, parent)) = tx
            .query_row("SELECT explicit, parent_id FROM recurrences WHERE id = ?1", [id], |r| {
                Ok((r.get::<_, bool>(0)?, r.get::<_, Option<i64>>(1)?))
            })
            .optional()?
        else {
            break;
        };
        let has_children: bool =
            tx.query_row("SELECT EXISTS (SELECT 1 FROM recurrences WHERE parent_id = ?1)", [id], |r| r.get(0))?;
        if explicit || has_children {
            break;
        }
        remove_rules(tx, id)?;
        rule = parent;
    }
    Ok(())
}

/// Tras mover una tarea recursiva, su regla pasa a colgar de la de su nueva madre (o del
/// primer nivel, si la madre no es recursiva) en la posición `index`, para que las próximas
/// copias salgan donde se ha dejado.
pub(crate) fn follow_move(tx: &Transaction, task: i64, parent: Option<i64>, index: usize) -> rusqlite::Result<()> {
    let Some(rule) = rule_of(tx, task)? else { return Ok(()) };
    let old: Option<i64> = tx.query_row("SELECT parent_id FROM recurrences WHERE id = ?1", [rule], |r| r.get(0))?;
    let new = match parent {
        Some(p) => rule_of(tx, p)?,
        None => None,
    };
    tx.execute(
        "UPDATE recurrences SET parent_id = ?2, position = ?3 WHERE id = ?1",
        params![rule, new, index as i64],
    )?;
    if old != new {
        prune(tx, old)?;
    }
    Ok(())
}

/// Crea en el día `day` (hoy) las copias de las tareas recursivas que tocan, y devuelve
/// cuántas tareas ha creado o enlazado. Si ya hay en el día una tarea con el mismo texto,
/// a cualquier nivel, se enlaza esa, donde está, en vez de crear otra.
pub fn generate(conn: &mut Connection, day: &str) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let changed = generate_in(&tx, day)?;
    tx.commit()?;
    Ok(changed)
}

struct Rule {
    id: i64,
    parent: Option<i64>,
    text: String,
    frequency: String,
    anchor: String,
    explicit: bool,
    /// `None` si la regla solo aloja hijas (no toca por sí misma) o sus datos no se entienden.
    schedule: Option<(Frequency, NaiveDate)>,
    last_date: String,
}

/// Todas las reglas, por madre (`None`, primer nivel) y en orden.
struct Rules(HashMap<Option<i64>, Vec<Rule>>);

impl Rules {
    fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let rules: Vec<(Option<i64>, Rule)> = conn
            .prepare(
                "SELECT id, parent_id, text, frequency, anchor, last_date, explicit FROM recurrences
                 ORDER BY position, id",
            )?
            .query_map([], |r| {
                let frequency: String = r.get(3)?;
                let anchor: String = r.get(4)?;
                // Una madre que solo aloja hijas no toca por sí misma, solo con ellas.
                let explicit: bool = r.get(6)?;
                let schedule = match (Frequency::parse(&frequency), parse_date(&anchor)) {
                    (Some(f), Some(a)) if explicit => Some((f, a)),
                    _ => None,
                };
                let parent: Option<i64> = r.get(1)?;
                // Una regla de antes de los temporizadores puede llevar algo como `[30m>5m]`.
                let text = tags::identity(&r.get::<_, String>(2)?);
                Ok((
                    parent,
                    Rule { id: r.get(0)?, parent, text, frequency, anchor, explicit, schedule, last_date: r.get(5)? },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let ids: std::collections::HashSet<i64> = rules.iter().map(|(_, r)| r.id).collect();
        let mut children: HashMap<Option<i64>, Vec<Rule>> = HashMap::new();
        for (parent, rule) in rules {
            // Una regla cuya madre ya no existe cuenta como de primer nivel.
            children.entry(parent.filter(|p| ids.contains(p))).or_default().push(rule);
        }
        Ok(Rules(children))
    }

    fn roots(&self) -> &[Rule] {
        self.0.get(&None).map_or(&[], Vec::as_slice)
    }

    fn kids(&self, rule: i64) -> &[Rule] {
        self.0.get(&Some(rule)).map_or(&[], Vec::as_slice)
    }

    /// Le toca el día `date` a ella o a alguna descendiente.
    fn needed(&self, rule: &Rule, date: NaiveDate) -> bool {
        rule.schedule.is_some_and(|(f, a)| is_due(f, a, date)) || self.kids(rule.id).iter().any(|k| self.needed(k, date))
    }
}

/// Copia de la regla que ya hay en el día `day`.
fn copy_on(conn: &Connection, rule: i64, day: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT id FROM tasks WHERE recurrence_id = ?1 AND date = ?2 ORDER BY id LIMIT 1",
        params![rule, day],
        |r| r.get(0),
    )
    .optional()
}

fn generate_in(tx: &Transaction, day: &str) -> rusqlite::Result<usize> {
    let Some(date) = parse_date(day) else { return Ok(0) };
    let rules = Rules::load(tx)?;
    let mut generator = Generator { tx, day, date, rules: &rules, changed: 0 };
    for rule in rules.roots() {
        generator.place(rule, None)?;
    }
    Ok(generator.changed)
}

struct Generator<'a> {
    tx: &'a Transaction<'a>,
    day: &'a str,
    date: NaiveDate,
    rules: &'a Rules,
    changed: usize,
}

impl Generator<'_> {
    fn place(&mut self, rule: &Rule, parent: Option<i64>) -> rusqlite::Result<()> {
        if !self.rules.needed(rule, self.date) {
            return Ok(());
        }
        let task = match copy_on(self.tx, rule.id, self.day)? {
            Some(task) => task,
            // Ya se creó hoy y se ha eliminado: no vuelve, ni ella ni sus hijas.
            None if rule.last_date.as_str() >= self.day => return Ok(()),
            None => match same_text(self.tx, self.day, &rule.text, None)? {
                Some(task) => {
                    // Si ya es copia de otra regla, sigue siéndolo; solo se usa como madre.
                    self.tx.execute(
                        "UPDATE tasks SET recurrence_id = ?2 WHERE id = ?1
                         AND (recurrence_id IS NULL OR recurrence_id NOT IN (SELECT id FROM recurrences))",
                        [task, rule.id],
                    )?;
                    self.changed += 1;
                    task
                }
                None => {
                    let position = next_position(self.tx, self.day, parent)?;
                    self.tx.execute(
                        "INSERT INTO tasks (date, text, parent_id, position, recurrence_id)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![self.day, rule.text, parent, position, rule.id],
                    )?;
                    self.changed += 1;
                    self.tx.last_insert_rowid()
                }
            },
        };
        self.tx.execute(
            "UPDATE recurrences SET last_date = ?2 WHERE id = ?1 AND last_date < ?2",
            params![rule.id, self.day],
        )?;
        for kid in self.rules.kids(rule.id) {
            self.place(kid, Some(task))?;
        }
        Ok(())
    }
}

// Los `///` de los tipos que salen por la API van en inglés: son sus descripciones en la
// especificación OpenAPI (`docs/openapi.json`).
/// A recurring task planned for a future day: it doesn't exist yet and can't be changed.
#[derive(Serialize, Debug, PartialEq, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    /// Rule id, not a task id.
    pub id: i64,
    /// Rule of its planned parent; `null` at the top level of the planned ones.
    pub parent_id: Option<i64>,
    pub text: String,
    /// `text` without its bracketed tags.
    pub title: String,
    /// What the tags in `text` say; `{}` without tags.
    pub tags: Tags,
    pub frequency: String,
    /// Order among all the day's planned tasks.
    pub position: i64,
}

/// Lo que `generate` crearía el día `day` si se llegara a él sin más cambios, sin escribir
/// nada. No incluye lo que el día ya tenga: las copias que ya existen ni las tareas con el
/// mismo texto, que se enlazarían; sus hijas previstas salen en el primer nivel. Si `day`
/// no es posterior a `today`, nada: hoy ya está creado y el pasado no se rellena.
pub fn preview(conn: &Connection, day: &str, today: &str) -> rusqlite::Result<Vec<Planned>> {
    if day <= today {
        return Ok(Vec::new());
    }
    preview_with(conn, &Rules::load(conn)?, day)
}

fn preview_with(conn: &Connection, rules: &Rules, day: &str) -> rusqlite::Result<Vec<Planned>> {
    let Some(date) = parse_date(day) else { return Ok(Vec::new()) };
    let mut planned = Vec::new();
    for rule in rules.roots() {
        plan(conn, rules, rule, None, day, date, &mut planned)?;
    }
    Ok(planned)
}

fn plan(
    conn: &Connection,
    rules: &Rules,
    rule: &Rule,
    parent: Option<i64>,
    day: &str,
    date: NaiveDate,
    out: &mut Vec<Planned>,
) -> rusqlite::Result<()> {
    if !rules.needed(rule, date) {
        return Ok(());
    }
    let shown = if copy_on(conn, rule.id, day)?.is_some() || same_text(conn, day, &rule.text, None)?.is_some() {
        None
    } else if rule.last_date.as_str() >= day {
        return Ok(());
    } else {
        let tags::Parsed { title, tags, .. } = tags::parse(&rule.text);
        out.push(Planned {
            id: rule.id,
            parent_id: parent,
            text: rule.text.clone(),
            title,
            tags,
            frequency: rule.frequency.clone(),
            position: out.len() as i64,
        });
        Some(rule.id)
    };
    for kid in rules.kids(rule.id) {
        plan(conn, rules, kid, shown, day, date, out)?;
    }
    Ok(())
}

/// Cuántas tareas recursivas hay previstas en cada día de `from` a `to` posterior a `today`.
/// Solo los días con alguna.
pub fn planned_counts(conn: &Connection, from: &str, to: &str, today: &str) -> rusqlite::Result<Vec<(String, usize)>> {
    let (Some(from), Some(to), Some(today)) = (parse_date(from), parse_date(to), parse_date(today)) else {
        return Ok(Vec::new());
    };
    let rules = Rules::load(conn)?;
    let mut counts = Vec::new();
    if rules.roots().is_empty() {
        return Ok(counts);
    }
    let mut date = from.max(today.succ_opt().unwrap_or(today));
    while date <= to {
        let day = date.to_string();
        let count = preview_with(conn, &rules, &day)?.len();
        if count > 0 {
            counts.push((day, count));
        }
        let Some(next) = date.succ_opt() else { break };
        date = next;
    }
    Ok(counts)
}

/// The rule of a recurring task (`/recurrences`), not the copy of a day.
#[derive(Serialize, Debug, PartialEq, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleInfo {
    pub id: i64,
    pub parent_id: Option<i64>,
    /// Text of the last edit of any of its copies, without the elapsed time of a timer; new copies get it.
    pub text: String,
    /// `text` without its bracketed tags.
    pub title: String,
    /// What the tags in `text` say; `{}` without tags.
    pub tags: Tags,
    /// `daily`, `weekly` or `monthly`.
    pub frequency: String,
    /// It only hosts recurring children: it's never due by itself, and its `frequency` is unused.
    pub host_only: bool,
    /// Date of the task when it was made recurring: gives the weekday (`weekly`) or the day of
    /// the month (`monthly`; the last one in shorter months).
    pub anchor: String,
    /// Last day with a copy: a deleted copy doesn't come back that day.
    pub last_date: String,
    /// Next day after today when it's due (itself or a descendant).
    pub next_date: Option<String>,
    /// Today's copy, if there is one.
    pub today_task_id: Option<i64>,
    /// Only in nested lists and in `/recurrences/{id}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(no_recursion)]
    pub children: Option<Vec<RuleInfo>>,
}

/// Cuántos días después de hoy se busca la próxima fecha. Una mensual toca como mucho
/// cada 31 días; el margen cubre reglas con la fecha de activación en el futuro.
const NEXT_DATE_SEARCH: u32 = 400;

impl Rules {
    fn all(&self) -> impl Iterator<Item = &Rule> {
        self.0.values().flatten()
    }

    fn next_date(&self, rule: &Rule, today: NaiveDate) -> Option<String> {
        let mut day = today;
        for _ in 0..NEXT_DATE_SEARCH {
            day = day.succ_opt()?;
            if self.needed(rule, day) {
                return Some(day.to_string());
            }
        }
        None
    }

    fn info(&self, conn: &Connection, rule: &Rule, today: &str, date: NaiveDate, tree: bool) -> rusqlite::Result<RuleInfo> {
        let children = if tree {
            Some(self.kids(rule.id).iter().map(|k| self.info(conn, k, today, date, true)).collect::<rusqlite::Result<_>>()?)
        } else {
            None
        };
        let tags::Parsed { title, tags, .. } = tags::parse(&rule.text);
        Ok(RuleInfo {
            id: rule.id,
            parent_id: rule.parent,
            text: rule.text.clone(),
            title,
            tags,
            frequency: rule.frequency.clone(),
            host_only: !rule.explicit,
            anchor: rule.anchor.clone(),
            last_date: rule.last_date.clone(),
            next_date: self.next_date(rule, date),
            today_task_id: copy_on(conn, rule.id, today)?,
            children,
        })
    }

    /// La regla y sus descendientes, de arriba abajo y en orden.
    fn walk<'a>(&'a self, rule: &'a Rule, out: &mut Vec<&'a Rule>) {
        out.push(rule);
        for kid in self.kids(rule.id) {
            self.walk(kid, out);
        }
    }
}

/// Todas las reglas: en árbol (`children`) o en lista plana, de arriba abajo.
pub fn rules(conn: &Connection, today: &str, tree: bool) -> rusqlite::Result<Vec<RuleInfo>> {
    let Some(date) = parse_date(today) else { return Ok(Vec::new()) };
    let rules = Rules::load(conn)?;
    if tree {
        return rules.roots().iter().map(|r| rules.info(conn, r, today, date, true)).collect();
    }
    let mut flat = Vec::new();
    for root in rules.roots() {
        rules.walk(root, &mut flat);
    }
    flat.into_iter().map(|r| rules.info(conn, r, today, date, false)).collect()
}

/// Una regla con sus descendientes (`children`), o `None` si no existe.
pub fn rule(conn: &Connection, id: i64, today: &str) -> rusqlite::Result<Option<RuleInfo>> {
    let Some(date) = parse_date(today) else { return Ok(None) };
    let rules = Rules::load(conn)?;
    let Some(rule) = rules.all().find(|r| r.id == id) else { return Ok(None) };
    rules.info(conn, rule, today, date, true).map(Some)
}

/// Las previstas de cada día de `from` a `to` posterior a `today`; solo los días con alguna.
pub fn upcoming(conn: &Connection, from: &str, to: &str, today: &str) -> rusqlite::Result<Vec<(String, Vec<Planned>)>> {
    let (Some(from), Some(to), Some(today)) = (parse_date(from), parse_date(to), parse_date(today)) else {
        return Ok(Vec::new());
    };
    let rules = Rules::load(conn)?;
    let mut days = Vec::new();
    let mut date = from.max(today.succ_opt().unwrap_or(today));
    while date <= to && !rules.roots().is_empty() {
        let day = date.to_string();
        let planned = preview_with(conn, &rules, &day)?;
        if !planned.is_empty() {
            days.push((day, planned));
        }
        let Some(next) = date.succ_opt() else { break };
        date = next;
    }
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::{Task, add, delete, list, move_to, open, update};

    fn date(text: &str) -> NaiveDate {
        parse_date(text).unwrap()
    }

    #[test]
    fn due_days() {
        let (d, w, m) = (Frequency::Daily, Frequency::Weekly, Frequency::Monthly);
        // 2026-12-09 es miércoles.
        let anchor = date("2026-12-09");
        assert!(is_due(d, anchor, date("2026-12-09")));
        assert!(is_due(d, anchor, date("2026-12-10")));
        assert!(!is_due(d, anchor, date("2026-12-08")));
        assert!(is_due(w, anchor, date("2026-12-16")));
        assert!(!is_due(w, anchor, date("2026-12-17")));
        assert!(!is_due(w, anchor, date("2026-12-02")));
        assert!(is_due(m, anchor, date("2027-01-09")));
        assert!(!is_due(m, anchor, date("2027-01-10")));
        // Un día 31 cae en el último día de los meses más cortos.
        let end = date("2027-01-31");
        assert!(is_due(m, end, date("2027-02-28")));
        assert!(is_due(m, end, date("2027-04-30")));
        assert!(!is_due(m, end, date("2027-04-29")));
        assert!(is_due(m, end, date("2028-02-29")));
        assert!(!is_due(m, end, date("2028-02-28")));
        assert!(is_due(m, end, date("2027-12-31")));
    }

    fn day_tasks(conn: &Connection, day: &str) -> Vec<Task> {
        list(conn, day).unwrap()
    }

    /// `(texto, texto de la madre)` de cada tarea del día, en orden de lista.
    fn tree(conn: &Connection, day: &str) -> Vec<(String, Option<String>)> {
        let tasks = day_tasks(conn, day);
        let text = |id| tasks.iter().find(|t| t.id == id).map(|t| t.text.clone());
        tasks.iter().map(|t| (t.text.clone(), t.parent_id.and_then(text))).collect()
    }

    fn pairs(items: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
        items.iter().map(|(a, b)| (a.to_string(), b.map(String::from))).collect()
    }

    #[test]
    fn mother_brings_current_children_only() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-09";
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", Some(a)).unwrap().id;
        add(&conn, day, "C", Some(b)).unwrap();
        add(&conn, day, "Otra", None).unwrap();
        set(&mut conn, a, Frequency::Daily, day).unwrap();
        // Una hija añadida después no se repite.
        add(&conn, day, "Después", Some(a)).unwrap();
        let tasks = day_tasks(&conn, day);
        assert!(tasks.iter().filter(|t| ["A", "B", "C"].contains(&t.text.as_str())).all(|t| t.recurrence.as_deref() == Some("daily")));
        assert!(tasks.iter().filter(|t| ["Otra", "Después"].contains(&t.text.as_str())).all(|t| t.recurrence.is_none()));

        assert_eq!(generate(&mut conn, "2026-12-10").unwrap(), 3);
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("A", None), ("B", Some("A")), ("C", Some("B"))]));
        // Repetir no duplica.
        assert_eq!(generate(&mut conn, "2026-12-10").unwrap(), 0);
        // Las copias nuevas salen pendientes.
        assert!(day_tasks(&conn, "2026-12-10").iter().all(|t| !t.done && !t.in_progress));
    }

    #[test]
    fn child_brings_its_mother_only() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-09";
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", Some(a)).unwrap().id;
        add(&conn, day, "Hermana", Some(a)).unwrap();
        // Hoy es el día siguiente: la copia de hoy se crea al momento.
        set(&mut conn, b, Frequency::Weekly, "2026-12-10").unwrap();
        assert!(day_tasks(&conn, "2026-12-10").is_empty());
        let marked: Vec<_> = day_tasks(&conn, day).into_iter().filter(|t| t.recurrence.is_some()).map(|t| t.text).collect();
        assert_eq!(marked, ["A", "B"]);
        generate(&mut conn, "2026-12-16").unwrap();
        assert_eq!(tree(&conn, "2026-12-16"), pairs(&[("A", None), ("B", Some("A"))]));
    }

    #[test]
    fn creates_today_at_once() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let a = add(&conn, "2026-12-09", "Regar", None).unwrap().id;
        set(&mut conn, a, Frequency::Daily, "2026-12-10").unwrap();
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("Regar", None)]));
        // Los días que la aplicación no estuvo abierta no se rellenan.
        generate(&mut conn, "2026-12-13").unwrap();
        assert!(day_tasks(&conn, "2026-12-12").is_empty());
        assert_eq!(day_tasks(&conn, "2026-12-13").len(), 1);
    }

    #[test]
    fn each_task_keeps_its_frequency() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-09"; // miércoles
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", Some(a)).unwrap().id;
        let c = add(&conn, day, "C", Some(a)).unwrap().id;
        set(&mut conn, b, Frequency::Weekly, day).unwrap();
        set(&mut conn, c, Frequency::Daily, day).unwrap();
        // Jueves: A aloja a C, la diaria.
        generate(&mut conn, "2026-12-10").unwrap();
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("A", None), ("C", Some("A"))]));
        // Miércoles siguiente: las dos.
        generate(&mut conn, "2026-12-16").unwrap();
        assert_eq!(tree(&conn, "2026-12-16"), pairs(&[("A", None), ("B", Some("A")), ("C", Some("A"))]));
    }

    #[test]
    fn deleting_a_copy_does_not_cancel() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let a = add(&conn, "2026-12-09", "A", None).unwrap().id;
        set(&mut conn, a, Frequency::Daily, "2026-12-09").unwrap();
        generate(&mut conn, "2026-12-10").unwrap();
        let copy = day_tasks(&conn, "2026-12-10")[0].id;
        delete(&conn, copy).unwrap();
        // No vuelve ese día, pero sí al siguiente.
        assert_eq!(generate(&mut conn, "2026-12-10").unwrap(), 0);
        assert!(day_tasks(&conn, "2026-12-10").is_empty());
        generate(&mut conn, "2026-12-11").unwrap();
        assert_eq!(day_tasks(&conn, "2026-12-11").len(), 1);
    }

    #[test]
    fn editing_changes_next_copies() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let a = add(&conn, "2026-12-09", "A", None).unwrap().id;
        set(&mut conn, a, Frequency::Daily, "2026-12-09").unwrap();
        update(&conn, a, "A editada", true, false).unwrap();
        generate(&mut conn, "2026-12-10").unwrap();
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("A editada", None)]));
    }

    #[test]
    fn reuses_a_task_with_the_same_text() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let a = add(&conn, "2026-12-09", "A", None).unwrap().id;
        add(&conn, "2026-12-09", "B", Some(a)).unwrap();
        set(&mut conn, a, Frequency::Daily, "2026-12-09").unwrap();
        let z = add(&conn, "2026-12-10", "Z", None).unwrap().id;
        let b = add(&conn, "2026-12-10", "b", Some(z)).unwrap().id;
        generate(&mut conn, "2026-12-10").unwrap();
        // B ya estaba (dentro de Z): se enlaza donde está y no se repite.
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("Z", None), ("b", Some("Z")), ("A", None)]));
        let tasks = day_tasks(&conn, "2026-12-10");
        assert_eq!(tasks.iter().find(|t| t.id == b).unwrap().recurrence.as_deref(), Some("daily"));
    }

    #[test]
    fn cancelling() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-09";
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", Some(a)).unwrap().id;
        let c = add(&conn, day, "C", Some(a)).unwrap().id;
        set(&mut conn, b, Frequency::Daily, day).unwrap();
        set(&mut conn, c, Frequency::Daily, day).unwrap();
        // Cancelar una hija: la madre sigue alojando a la otra.
        cancel(&mut conn, b).unwrap();
        generate(&mut conn, "2026-12-10").unwrap();
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("A", None), ("C", Some("A"))]));
        // Una madre que solo aloja no sale sola aunque su frecuencia coincida.
        let (w, x) = (add(&conn, day, "W", None).unwrap().id, add(&conn, day, "Diaria", None).unwrap().id);
        let y = add(&conn, day, "Semanal", Some(w)).unwrap().id;
        move_to(&mut conn, x, Some(w), 0).unwrap();
        set(&mut conn, x, Frequency::Daily, day).unwrap();
        set(&mut conn, y, Frequency::Weekly, day).unwrap();
        cancel(&mut conn, x).unwrap();
        generate(&mut conn, "2026-12-11").unwrap();
        assert!(day_tasks(&conn, "2026-12-11").iter().all(|t| t.text != "W"));
        cancel(&mut conn, y).unwrap();
        // Cancelar la última: la madre, que solo la alojaba, deja de repetirse.
        cancel(&mut conn, c).unwrap();
        assert!(day_tasks(&conn, day).iter().all(|t| t.recurrence.is_none()));
        // Las copias que ya existían se quedan como tareas normales.
        assert!(day_tasks(&conn, "2026-12-10").iter().all(|t| t.recurrence.is_none()));
        generate(&mut conn, "2026-12-12").unwrap();
        assert!(day_tasks(&conn, "2026-12-12").is_empty());

        // Una madre recursiva por sí misma sigue siéndolo aunque se cancelen sus hijas;
        // cancelarla a ella cancela las hijas.
        set(&mut conn, a, Frequency::Daily, day).unwrap();
        cancel(&mut conn, b).unwrap();
        let state = |text: &str| day_tasks(&conn, day).into_iter().find(|t| t.text == text).unwrap().recurrence;
        assert_eq!((state("A").as_deref(), state("B"), state("C").as_deref()), (Some("daily"), None, Some("daily")));
        cancel(&mut conn, a).unwrap();
        assert!(day_tasks(&conn, day).iter().all(|t| t.recurrence.is_none()));
        assert_eq!(cancel(&mut conn, 999), Err(MoveError::NotFound));
        assert_eq!(set(&mut conn, 999, Frequency::Daily, day), Err(MoveError::NotFound));
    }

    #[test]
    fn moving_follows() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let day = "2026-12-09";
        let a = add(&conn, day, "A", None).unwrap().id;
        let b = add(&conn, day, "B", Some(a)).unwrap().id;
        set(&mut conn, b, Frequency::Daily, day).unwrap();
        // Sacar B al primer nivel: A, que solo la alojaba, deja de repetirse.
        move_to(&mut conn, b, None, 0).unwrap();
        generate(&mut conn, "2026-12-10").unwrap();
        assert_eq!(tree(&conn, "2026-12-10"), pairs(&[("B", None)]));
        assert!(day_tasks(&conn, day).iter().find(|t| t.id == a).unwrap().recurrence.is_none());
    }

    #[test]
    fn previews_future_days_without_writing() {
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let today = "2026-12-10"; // jueves
        let a = add(&conn, today, "A", None).unwrap().id;
        add(&conn, today, "B", Some(a)).unwrap();
        let w = add(&conn, today, "Semanal", None).unwrap().id;
        set(&mut conn, a, Frequency::Daily, today).unwrap();
        set(&mut conn, w, Frequency::Weekly, today).unwrap();

        let texts = |day: &str| -> Vec<(String, Option<i64>)> {
            preview(&conn, day, today).unwrap().into_iter().map(|p| (p.text, p.parent_id)).collect()
        };
        // Las previstas y las reglas llevan también el título y las etiquetas de su texto.
        crate::tasks::update(&conn, w, "Semanal [9:30]", false, false).unwrap();
        let planned = preview(&conn, "2026-12-17", today).unwrap().into_iter().find(|p| p.title == "Semanal").unwrap();
        assert_eq!(planned.tags.time.unwrap().start, "09:30");
        let info = rules(&conn, today, false).unwrap().into_iter().find(|r| r.id == planned.id).unwrap();
        assert_eq!((info.text.as_str(), info.title.as_str()), ("Semanal [9:30]", "Semanal"));
        crate::tasks::update(&conn, w, "Semanal", false, false).unwrap();
        // Hoy y el pasado no tienen vista previa.
        assert!(texts(today).is_empty() && texts("2026-12-09").is_empty());
        let tomorrow = preview(&conn, "2026-12-11", today).unwrap();
        assert_eq!(tomorrow.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!((tomorrow[0].parent_id, tomorrow[1].parent_id), (None, Some(tomorrow[0].id)));
        assert_eq!(texts("2026-12-17").len(), 3);
        // Lo que el día ya tiene no se repite; sus hijas previstas salen en el primer nivel.
        add(&conn, "2026-12-12", "a", None).unwrap();
        assert_eq!(texts("2026-12-12"), [("B".to_string(), None)]);
        // No escribe nada.
        assert!(day_tasks(&conn, "2026-12-11").is_empty());
        // Cancelar desde una prevista (por su regla) cancela la tarea y sus hijas.
        let weekly = preview(&conn, "2026-12-17", today).unwrap().into_iter().find(|p| p.text == "Semanal").unwrap();
        cancel_rule(&mut conn, weekly.id).unwrap();
        assert!(day_tasks(&conn, today).iter().find(|t| t.id == w).unwrap().recurrence.is_none());
        assert_eq!(cancel_rule(&mut conn, weekly.id), Err(MoveError::NotFound));
        set(&mut conn, w, Frequency::Weekly, today).unwrap();

        let counts = planned_counts(&conn, "2026-12-07", "2026-12-17", today).unwrap();
        let days: Vec<_> = counts.iter().map(|(d, n)| (d.as_str(), *n)).collect();
        assert_eq!(days, [("2026-12-11", 2), ("2026-12-12", 1), ("2026-12-13", 2), ("2026-12-14", 2), ("2026-12-15", 2), ("2026-12-16", 2), ("2026-12-17", 3)]);
    }

    /// El tiempo transcurrido no pasa a la regla ni a las copias nuevas, y no hace distinta a la
    /// copia de hoy.
    #[test]
    fn copies_start_with_the_timer_at_zero() {
        use crate::tasks::{Edit, pause_timer, start_timer, update_in};
        let d = tempfile::tempdir().unwrap();
        let mut conn = open(&d.path().join("t.db")).unwrap();
        let (day, next) = ("2026-12-09", "2026-12-10");
        let rule_text = |conn: &Connection| -> String { conn.query_row("SELECT text FROM recurrences", [], |r| r.get(0)).unwrap() };
        // Ya llevaba tiempo al hacerla recursiva.
        let a = add(&conn, day, "Informe [30m>5m]", None).unwrap().id;
        set(&mut conn, a, Frequency::Daily, day).unwrap();
        assert_eq!(rule_text(&conn), "Informe [30m]");
        // Pausar, completar o cambiar a mano lo transcurrido no cambia la regla.
        start_timer(&conn, a, 0).unwrap();
        pause_timer(&conn, a, 60_000).unwrap();
        assert_eq!(day_tasks(&conn, day)[0].text, "Informe [30m>6m]");
        update(&conn, a, "Informe [30m>10m]", true, false).unwrap();
        assert_eq!(rule_text(&conn), "Informe [30m]");
        // Cambiar otra cosa, sí, pero sin lo transcurrido.
        update(&conn, a, "Informe [45m>10m] [!]", true, false).unwrap();
        assert_eq!(rule_text(&conn), "Informe [45m] [!]");
        // Tampoco con el tiempo que se escribe al completarla en la misma edición.
        start_timer(&conn, a, 0).unwrap();
        update_in(&conn, a, Edit { text: "Informe [50m>10m]", base_text: None, done: true, in_progress: false }, 60_000).unwrap();
        assert_eq!((day_tasks(&conn, day)[0].text.as_str(), rule_text(&conn).as_str()), ("Informe [50m>11m]", "Informe [50m]"));
        assert_eq!(generate(&mut conn, day).unwrap(), 0, "no se duplica hoy");

        // La vista previa y la copia de mañana, a cero.
        let planned = preview(&conn, next, day).unwrap();
        assert_eq!(planned.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["Informe [50m]"]);
        assert_eq!(rules(&conn, day, false).unwrap()[0].text, "Informe [50m]");
        // Con una igual ya empezada mañana: ni se prevé ni se crea otra, se enlaza esa.
        let b = add(&conn, next, "informe [50m>3m]", None).unwrap().id;
        assert!(preview(&conn, next, day).unwrap().is_empty());
        assert_eq!(planned_counts(&conn, next, next, day).unwrap(), []);
        assert_eq!(generate(&mut conn, next).unwrap(), 1);
        let tomorrow = day_tasks(&conn, next);
        assert_eq!((tomorrow.len(), tomorrow[0].id, tomorrow[0].text.as_str()), (1, b, "informe [50m>3m]"));
        assert_eq!(tomorrow[0].recurrence.as_deref(), Some("daily"));
        generate(&mut conn, "2026-12-11").unwrap();
        let copy = &day_tasks(&conn, "2026-12-11")[0];
        assert_eq!((copy.text.as_str(), copy.timer_state()), ("Informe [50m]", Some(crate::tasks::TimerState::Idle)));

        // Una regla guardada con tiempo (de antes de los temporizadores) tampoco lo pasa.
        conn.execute("UPDATE recurrences SET text = 'Informe [50m>7m]'", []).unwrap();
        assert_eq!(preview(&conn, "2026-12-12", "2026-12-11").unwrap()[0].text, "Informe [50m]");
        generate(&mut conn, "2026-12-12").unwrap();
        assert_eq!(day_tasks(&conn, "2026-12-12")[0].text, "Informe [50m]");
    }
}
