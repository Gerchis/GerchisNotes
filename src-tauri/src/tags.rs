//! Etiquetas dentro del texto de una tarea: `[15:00]`, `[15:00-16:00]`, `[!]`, `[30m]`, `[>]`,
//! las de aviso (`[15:00!]`, `[15:00 !10m]`, `[30m!]`), personas (`[@Ana]`), categorías (`#trabajo`)
//! y enlaces. La gramática completa está en `docs/etiquetas.md`.
//!
//! El texto es la única fuente: `title` y `tags` se deducen de él al leer la tarea y no se
//! guardan. Es el único analizador; la interfaz recibe el resultado y no mira corchetes.
//!
//! También escribe el tiempo transcurrido de los temporizadores (`with_elapsed`), y da el texto
//! con el que se comparan las tareas (`identity`), que no lo lleva.

use std::ops::Range;

use serde::Serialize;

// Los `///` de los tipos que salen por la API van en inglés: son sus descripciones en la
// especificación OpenAPI (`docs/openapi.json`).
/// What the tags in the text of a task say. Only what is there: `{}` without tags.
#[derive(Serialize, Debug, Default, PartialEq, Clone, utoipa::ToSchema)]
pub struct Tags {
    /// `[15:00]` or `[15:00-16:00]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub time: Option<Time>,
    /// 1 with `[!]` (high), 2 with `[!!]` (urgent).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub priority: Option<u8>,
    /// `[30m]` (countdown) or `[>]` (stopwatch). How it is going is in the task's `timer`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub timer: Option<Timer>,
    /// The `http://` and `https://` addresses, as written and in the order of `title`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// `#work`, without the `#`, in the order of the text. Not repeated, ignoring case.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// `[@Ana]`, only the name, in the order of the text. Not repeated, ignoring case. `title` has them as `@Ana`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<String>,
}

/// A time of the task's day, local, as `HH:MM` (24 hours).
#[derive(Serialize, Debug, PartialEq, Clone, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Time {
    /// Without `end`, the time limit.
    pub start: String,
    /// Later than `start`, on the same day.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub end: Option<String>,
    /// How many minutes before `start` the app shows a notification: 0 with `[15:00!]`, 10 with
    /// `[15:00 !10m]`. Without it, no notification.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub notify_before: Option<u32>,
}

/// The timer of a task, as its tag says.
#[derive(Serialize, Debug, PartialEq, Clone, utoipa::ToSchema)]
pub struct Timer {
    pub kind: TimerKind,
    /// Seconds, from 1 to 86400. Only in a countdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub duration: Option<u32>,
    /// `true` with `[30m!]`: the app shows a notification at zero. Otherwise it's not there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schema(required = false)]
    pub notify: bool,
}

/// `countdown` goes down from its duration, and below zero; `stopwatch` goes up from 0.
#[derive(Serialize, Debug, PartialEq, Clone, Copy, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimerKind {
    Countdown,
    Stopwatch,
}

/// Lo más que dura una cuenta atrás: 24 horas.
const MAX_DURATION: u32 = 24 * 3600;
/// Lo más que se adelanta el aviso de una hora: 24 horas.
const MAX_NOTICE: u32 = 24 * 3600;
/// Lo más que ocupa el nombre de una persona, en caracteres.
const MAX_NAME: usize = 40;
/// Lo que puede ir justo detrás de una categoría o una persona, antes de un espacio o del final.
const CLOSING: &[char] = &['.', ',', ';', ':', '!', '?', '…', ')'];
/// Lo más que se escribe como transcurrido: `99h59m59s`.
pub const MAX_ELAPSED: u32 = 100 * 3600 - 1;

#[derive(Debug, PartialEq)]
pub struct Parsed {
    /// El texto sin las etiquetas entre corchetes. Se quedan los enlaces, las categorías y las
    /// personas, estas sin corchetes: `@Ana`.
    pub title: String,
    pub tags: Tags,
    /// Segundos transcurridos que dice la etiqueta del temporizador; 0 si no los lleva.
    pub elapsed: u32,
}

/// Una etiqueta entre corchetes bien escrita.
enum Tag {
    Time(Time),
    Priority(u8),
    Timer(Timer, u32),
    Person(String),
}

/// Nunca falla: lo que no se reconoce se queda en el título.
pub fn parse(text: &str) -> Parsed {
    let links = links(text);
    let mut tags = Tags::default();
    let mut title = String::with_capacity(text.len());
    let mut kept = 0;
    let mut elapsed = 0;
    let bracketed = bracketed(text, &links);
    tags.categories = categories(text, &links, &bracketed);
    for (range, tag) in bracketed {
        // Una de cada tipo, salvo las personas: vale la primera y las demás se quedan como texto.
        let mut person = None;
        match tag {
            Tag::Time(time) if tags.time.is_none() => tags.time = Some(time),
            Tag::Priority(priority) if tags.priority.is_none() => tags.priority = Some(priority),
            Tag::Timer(timer, seconds) if tags.timer.is_none() => {
                tags.timer = Some(timer);
                elapsed = seconds;
            }
            Tag::Person(name) => person = Some(name),
            _ => continue,
        }
        title.push_str(&text[kept..range.start]);
        if let Some(name) = person {
            // Con un espacio delante, por si va pegada a otra etiqueta.
            title.push_str(" @");
            title.push_str(&name);
            push_new(&mut tags.people, name);
        }
        kept = range.end;
    }
    title.push_str(&text[kept..]);
    tags.links = links.into_iter().map(|range| text[range].to_string()).collect();
    Parsed { title: title.split_whitespace().collect::<Vec<_>>().join(" "), tags, elapsed }
}

/// Añade `name` si no está ya, sin distinguir mayúsculas.
fn push_new(names: &mut Vec<String>, name: String) {
    if !names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
        names.push(name);
    }
}

/// Las categorías, sin `#`, fuera de los enlaces y de las etiquetas entre corchetes.
fn categories(text: &str, links: &[Range<usize>], bracketed: &[(Range<usize>, Tag)]) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices('#') {
        let loose = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        if !loose || links.iter().chain(bracketed.iter().map(|(range, _)| range)).any(|r| r.contains(&at)) {
            continue;
        }
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))).unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        if name.starts_with(char::is_alphabetic) && !name.ends_with('/') && closes(after) {
            push_new(&mut found, name.to_string());
        }
    }
    found
}

/// Si `text` empieza por un espacio o se acaba, quizá tras algo de puntuación.
fn closes(text: &str) -> bool {
    text.trim_start_matches(CLOSING).chars().next().is_none_or(char::is_whitespace)
}

/// Segundos transcurridos que dice el texto; `None` si no tiene temporizador.
pub fn elapsed(text: &str) -> Option<u32> {
    let parsed = parse(text);
    parsed.tags.timer.map(|_| parsed.elapsed)
}

/// El texto con `elapsed` segundos en su temporizador, con tope en `MAX_ELAPSED`: `[30m>12m3s]`,
/// o `[30m]` si es 0. Solo cambia esa etiqueta, y la duración se queda como se escribió. El `!`
/// del aviso va siempre detrás de la duración: `[30m!>12m3s]`. Sin temporizador, el mismo texto.
pub fn with_elapsed(text: &str, elapsed: u32) -> String {
    let first = bracketed(text, &links(text)).into_iter().find(|(_, tag)| matches!(tag, Tag::Timer(..)));
    let Some((range, _)) = first else { return text.to_string() };
    let Some(TimerParts { target, notify, .. }) = timer_parts(text[range.start + 1..range.end - 1].trim()) else {
        return text.to_string();
    };
    let bang = if notify { "!" } else { "" };
    let spent = duration_text(elapsed.min(MAX_ELAPSED));
    // El `>` del cronómetro es la propia etiqueta; el de la cuenta atrás solo está si hay algo.
    let arrow = if target.is_empty() || !spent.is_empty() { ">" } else { "" };
    format!("{}[{target}{bang}{arrow}{spent}]{}", &text[..range.start], &text[range.end..])
}

/// El texto para comparar tareas y para las reglas recursivas: sin el tiempo transcurrido.
/// `Informe [30m]` e `Informe [30m>12m3s]` son la misma tarea.
pub fn identity(text: &str) -> String {
    with_elapsed(text, 0)
}

/// `1h5s`: sin las unidades a cero; vacío si es 0.
fn duration_text(seconds: u32) -> String {
    [(seconds / 3600, 'h'), (seconds / 60 % 60, 'm'), (seconds % 60, 's')]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect()
}

/// Dónde están los enlaces: hasta el siguiente espacio, sin la puntuación final.
fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((start, scheme)) = next_scheme(text, from) {
        let rest = &text[start..];
        let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
        let link = trim_link(word);
        if link.len() > scheme {
            found.push(start..start + link.len());
        }
        from = start + word.len();
    }
    found
}

/// El siguiente `http://` o `https://` desde `from`, y su longitud.
fn next_scheme(text: &str, from: usize) -> Option<(usize, usize)> {
    text[from..].char_indices().map(|(i, _)| from + i).find_map(|i| {
        ["https://", "http://"]
            .iter()
            .find(|s| text.as_bytes()[i..].get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s.as_bytes())))
            .map(|s| (i, s.len()))
    })
}

/// Quita la puntuación del final, y cada `)` que no tenga su `(` dentro del enlace.
fn trim_link(mut link: &str) -> &str {
    while let Some(last) = link.chars().last() {
        let unmatched = || link.matches(')').count() > link.matches('(').count();
        if !matches!(last, '.' | ',' | ';' | ':' | '!' | '?') && !(last == ')' && unmatched()) {
            break;
        }
        link = &link[..link.len() - last.len_utf8()];
    }
    link
}

/// Las etiquetas entre corchetes sueltas, en orden. Varias seguidas (`[!][15:00]`) cuentan si
/// el grupo entero está suelto: entre espacios, o al principio o al final del texto. Detrás de una
/// persona vale también la puntuación, porque es parte de la frase: `Llamar a [@Ana], urgente`.
fn bracketed(text: &str, links: &[Range<usize>]) -> Vec<(Range<usize>, Tag)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find('[').map(|i| at + i) {
        // Un `[` dentro de un enlace no abre nada.
        if let Some(link) = links.iter().find(|l| l.contains(&start)) {
            at = link.end;
            continue;
        }
        let mut end = start;
        let mut group = Vec::new();
        while let Some((next, tag)) = tag_at(text, end) {
            group.push((end..next, tag));
            end = next;
        }
        let loose = text[..start].chars().next_back().is_none_or(char::is_whitespace)
            && (text[end..].chars().next().is_none_or(char::is_whitespace)
                || matches!(group.last(), Some((_, Tag::Person(_)))) && closes(&text[end..]));
        if loose {
            found.append(&mut group);
        }
        at = end.max(start + 1);
    }
    found
}

/// La etiqueta que empieza justo en `start`, y dónde acaba.
fn tag_at(text: &str, start: usize) -> Option<(usize, Tag)> {
    let inner = text[start..].strip_prefix('[')?;
    let inner = &inner[..inner.find(']')?];
    let tag = match inner.trim() {
        "!" => Tag::Priority(1),
        "!!" => Tag::Priority(2),
        other => match other.strip_prefix('@') {
            Some(name) => Tag::Person(person(name)?),
            None => time(other).map(Tag::Time).or_else(|| timer(other))?,
        },
    };
    Some((start + inner.len() + 2, tag))
}

/// El nombre de una persona, con un solo espacio entre palabras, como en el título.
fn person(text: &str) -> Option<String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let valid = name.chars().count() <= MAX_NAME && name.contains(char::is_alphanumeric) && !name.contains('[') && links(&name).is_empty();
    valid.then_some(name)
}

/// `15:00`, o `15:00-16:00` si el final es posterior al principio; con aviso, `15:00!` o
/// `15:00 !10m`.
fn time(text: &str) -> Option<Time> {
    let show = |(h, m): (u8, u8)| format!("{h:02}:{m:02}");
    let (text, notify_before) = match text.split_once('!') {
        Some((time, before)) => (time.trim_end(), Some(notice(before)?)),
        None => (text, None),
    };
    let Some((start, end)) = text.split_once(['-', '–']) else {
        return Some(Time { start: show(hour(text)?), end: None, notify_before });
    };
    let (start, end) = (hour(start.trim())?, hour(end.trim())?);
    (end > start).then(|| Time { start: show(start), end: Some(show(end)), notify_before })
}

/// Minutos de antelación de un aviso, lo que va detrás de `!`: nada, a la hora; `10m` o `1h30m`,
/// antes. Solo minutos enteros.
fn notice(text: &str) -> Option<u32> {
    if text.is_empty() {
        return Some(0);
    }
    seconds(text).filter(|s| s % 60 == 0 && *s <= MAX_NOTICE).map(|s| s / 60)
}

/// `H:MM` o `HH:MM`, de `0:00` a `23:59`.
fn hour(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.split_once(':')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !(1..=2).contains(&h.len()) || m.len() != 2 || !digits(h) || !digits(m) {
        return None;
    }
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// Las partes de un temporizador, aún sin comprobar.
struct TimerParts<'a> {
    /// La duración; vacía en el cronómetro.
    target: &'a str,
    /// Lo que va detrás de `>`, si lo hay.
    spent: Option<&'a str>,
    notify: bool,
}

/// El `!` del aviso va detrás de la duración o al final, pero no en los dos sitios.
fn timer_parts(text: &str) -> Option<TimerParts<'_>> {
    let bang = |part: &'_ str| part.ends_with('!');
    let (target, spent) = match text.split_once('>') {
        Some((target, spent)) => (target, Some(spent)),
        None => (text, None),
    };
    let (first, last) = (bang(target), spent.is_some_and(bang));
    if first && last {
        return None;
    }
    let target = if first { target[..target.len() - 1].trim_end() } else { target };
    let spent = if last { spent.map(|s| s[..s.len() - 1].trim_end()) } else { spent };
    Some(TimerParts { target, spent, notify: first || last })
}

/// `30m`, `30m>12m3s`, `>` o `>12m3s`; con aviso, `30m!`, `30m!>12m3s` o `30m>12m3s!`.
fn timer(text: &str) -> Option<Tag> {
    let TimerParts { target, spent, notify } = timer_parts(text)?;
    let timer = if target.is_empty() {
        spent?;
        // Un cronómetro no llega a ningún sitio: no puede avisar.
        if notify {
            return None;
        }
        Timer { kind: TimerKind::Stopwatch, duration: None, notify }
    } else {
        let duration = seconds(target).filter(|d| (1..=MAX_DURATION).contains(d))?;
        Timer { kind: TimerKind::Countdown, duration: Some(duration), notify }
    };
    let elapsed = match spent {
        None => 0,
        Some("") if target.is_empty() => 0,
        Some(spent) => seconds(spent).filter(|e| *e <= MAX_ELAPSED)?,
    };
    Some(Tag::Timer(timer, elapsed))
}

/// `90m`, `1h30m`, `12m3s`: horas, minutos y segundos, en ese orden y sin espacios. Solo la
/// primera unidad puede pasar de 59.
fn seconds(text: &str) -> Option<u32> {
    let mut rest = text;
    let mut total: Option<u32> = None;
    for (unit, size) in [(b'h', 3600), (b'm', 60), (b's', 1)] {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !rest.as_bytes().get(digits).is_some_and(|b| b.eq_ignore_ascii_case(&unit)) {
            continue;
        }
        let n: u32 = rest[..digits].parse().ok()?;
        if total.is_some() && n > 59 {
            return None;
        }
        total = Some(total.unwrap_or(0).checked_add(n.checked_mul(size)?)?);
        rest = &rest[digits + 1..];
    }
    total.filter(|_| rest.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(start: &str) -> Tags {
        Tags { time: Some(Time { start: start.into(), end: None, notify_before: None }), ..Default::default() }
    }

    fn span(start: &str, end: &str) -> Tags {
        Tags { time: Some(Time { start: start.into(), end: Some(end.into()), notify_before: None }), ..Default::default() }
    }

    fn priority(level: u8) -> Tags {
        Tags { priority: Some(level), ..Default::default() }
    }

    fn countdown(duration: u32) -> Tags {
        Tags { timer: Some(Timer { kind: TimerKind::Countdown, duration: Some(duration), notify: false }), ..Default::default() }
    }

    /// Las mismas etiquetas, con aviso: la hora, `before` minutos antes.
    fn notified(mut tags: Tags, before: u32) -> Tags {
        if let Some(time) = &mut tags.time {
            time.notify_before = Some(before);
        }
        if let Some(timer) = &mut tags.timer {
            timer.notify = true;
        }
        tags
    }

    fn stopwatch() -> Tags {
        Tags { timer: Some(Timer { kind: TimerKind::Stopwatch, duration: None, notify: false }), ..Default::default() }
    }

    fn check(text: &str, title: &str, tags: Tags) {
        check_timer(text, title, tags, 0);
    }

    fn check_timer(text: &str, title: &str, tags: Tags, elapsed: u32) {
        assert_eq!(parse(text), Parsed { title: title.into(), tags, elapsed }, "{text}");
    }

    /// Lo que no se reconoce se queda como está.
    fn plain(text: &str) {
        check(text, text, Tags::default());
    }

    fn links_of(text: &str) -> Vec<String> {
        parse(text).tags.links
    }

    /// Las filas de la tabla «Título» del diseño.
    #[test]
    fn titles_of_the_design() {
        check("Reunión [15:00-16:00] con Ana [!]", "Reunión con Ana", Tags { priority: Some(1), ..span("15:00", "16:00") });
        check("Leer [borrador] [10:00] [11:00]", "Leer [borrador] [11:00]", limit("10:00"));
        check("Ver https://a.com/x.", "Ver https://a.com/x.", Tags { links: vec!["https://a.com/x".into()], ..Default::default() });
        plain("Cena [23:00-01:00]");
        check("[30m]", "", countdown(1800));
        check_timer("Informe [30m>12m3s]", "Informe", countdown(1800), 723);
        check("Llamada [>]", "Llamada", stopwatch());
    }

    #[test]
    fn countdowns() {
        for (text, duration) in [
            ("a [30m]", 1800), ("a [30M]", 1800), ("a [ 30m ]", 1800), ("a [2h]", 7200), ("a [1h30m]", 5400), ("a [90m]", 5400),
            ("a [1H30m5S]", 5405), ("a [1h5s]", 3605), ("a [1s]", 1), ("a [90s]", 90), ("a [24h]", 86400), ("a [1440m]", 86400),
        ] {
            check(text, "a", countdown(duration));
        }
        for text in [
            "[0m]", "[0h0m0s]", "[25h]", "[24h1s]", "[1441m]", "[30]", "[m]", "[1h60m]", "[1m60s]", "[30m1h]", "[1h 30m]", "[1h30]",
            "[1.5h]", "[-5m]", "[+5m]", "[5min]", "[1h1h]", "[٣m]", "[99999999999m]", "[2000000h]", "[1d]",
        ] {
            plain(text);
        }
    }

    #[test]
    fn elapsed_times() {
        check_timer("a [30m>5m]", "a", countdown(1800), 300);
        check_timer("a [ 30M>5M ]", "a", countdown(1800), 300);
        check_timer("a [30m>35m10s]", "a", countdown(1800), 2110);
        check_timer("a [30m>90s]", "a", countdown(1800), 90);
        check_timer("a [30m>0s]", "a", countdown(1800), 0);
        check_timer("a [30m>99h59m59s]", "a", countdown(1800), MAX_ELAPSED);
        check_timer("a [>12m3s]", "a", stopwatch(), 723);
        check("a [ > ]", "a", stopwatch());
        for text in ["[30m>]", "[30m>100h]", "[>100h]", "[>6000m]", "[30m>5]", "[30m > 5m]", "[> 5m]", "[30m>5m>1m]", "[>>]", "[>2026-12-28]", "[0m>5m]"] {
            plain(text);
        }
        assert_eq!((elapsed("a [30m]"), elapsed("a [>5m]"), elapsed("a [5]")), (Some(0), Some(300), None));
    }

    /// Una tarea tiene un solo temporizador: el segundo se queda como texto, aunque sea del otro tipo.
    #[test]
    fn one_timer() {
        check("a [30m] [>5m]", "a [>5m]", countdown(1800));
        check("a [>] [30m]", "a [30m]", stopwatch());
        assert_eq!(with_elapsed("a [30m] [45m>1m]", 60), "a [30m>1m] [45m>1m]");
        assert_eq!(identity("a [30m>5m] [45m>1m]"), "a [30m] [45m>1m]");
    }

    #[test]
    fn writes_elapsed() {
        for (text, seconds, expected) in [
            ("Informe [30m]", 723, "Informe [30m>12m3s]"),
            ("Informe [30m>5m]", 723, "Informe [30m>12m3s]"),
            ("Informe [30m>5m]", 0, "Informe [30m]"),
            ("Informe [30m]", 3605, "Informe [30m>1h5s]"),
            ("Informe [90m]", 5400, "Informe [90m>1h30m]"),
            ("Informe [ 30M>5m ]", 60, "Informe [30M>1m]"),
            ("Informe [30m]", u32::MAX, "Informe [30m>99h59m59s]"),
            ("Llamada [>]", 723, "Llamada [>12m3s]"),
            ("Llamada [>5m]", 0, "Llamada [>]"),
            // Lo demás se queda como estaba, también los espacios y las etiquetas pegadas.
            ("  Ñ  [!][30m][15:00]  https://a.com/[30m]  [b] ", 1, "  Ñ  [!][30m>1s][15:00]  https://a.com/[30m]  [b] "),
            // Lo que no es una etiqueta no se toca.
            ("Informe", 60, "Informe"),
            ("lista[30m]", 60, "lista[30m]"),
            ("https://a.com/[30m]", 60, "https://a.com/[30m]"),
            ("Llamada [>!]", 60, "Llamada [>!]"),
            // El aviso se conserva, siempre detrás de la duración.
            ("Informe [30m!]", 723, "Informe [30m!>12m3s]"),
            ("Informe [30m!>5m]", 1800, "Informe [30m!>30m]"),
            ("Informe [30m>5m!]", 723, "Informe [30m!>12m3s]"),
            ("Informe [30m>5m !]", 0, "Informe [30m!]"),
            ("Informe [ 30m ! ]", 0, "Informe [30m!]"),
        ] {
            assert_eq!(with_elapsed(text, seconds), expected, "{text}");
        }
    }

    /// Lo escrito se lee igual, y volver a escribirlo no cambia nada.
    #[test]
    fn elapsed_round_trip() {
        for text in ["a [30m] b", "[!][1h30m>5m]", "[30m!>1m] [15:00 !5m]", "[>]", "[15:00] a [>1s] [30m]"] {
            for seconds in [0, 1, 59, 60, 61, 3599, 3600, 3601, 3660, 7325, 86400, MAX_ELAPSED] {
                let written = with_elapsed(text, seconds);
                assert_eq!(elapsed(&written), Some(seconds), "{written}");
                assert_eq!(with_elapsed(&written, seconds), written);
                assert_eq!(identity(&written), identity(text));
                let (before, after) = (parse(text), parse(&written));
                assert_eq!((before.title, before.tags), (after.title, after.tags), "{written}");
            }
        }
    }

    #[test]
    fn identity_only_ignores_elapsed() {
        assert_eq!(identity("Informe [30m>12m3s]"), "Informe [30m]");
        assert_eq!(identity("Llamada [>5m]"), "Llamada [>]");
        // El aviso sí cuenta: con él es otra tarea.
        assert_eq!(identity("Informe [30m!>5m]"), "Informe [30m!]");
        // Los espacios de esa etiqueta tampoco cuentan: al pausar se escribe sin ellos.
        assert_eq!(identity("Informe [ 30m ]"), "Informe [30m]");
        for text in ["Informe [45m]", "Informe [15:00] [!]", "Informe [ 15:00 ]", "INFORME", "Informe [30m!]", " a  b "] {
            assert_eq!(identity(text), text);
        }
    }

    #[test]
    fn times() {
        check("a [15:00]", "a", limit("15:00"));
        check("a [0:00]", "a", limit("00:00"));
        check("a [9:05]", "a", limit("09:05"));
        check("a [09:05]", "a", limit("09:05"));
        check("a [23:59]", "a", limit("23:59"));
        check("a [ 15:00 ]", "a", limit("15:00"));
        for text in ["[25:00]", "[24:00]", "[15:60]", "[15:0]", "[15]", "[:30]", "[015:00]", "[+5:00]", "[15:00:00]", "[15.00]", "[3pm]", "[]", "[ ]", "[٣:٠٠]"] {
            plain(text);
        }
    }

    #[test]
    fn spans() {
        for text in ["a [15:00-16:00]", "a [15:00–16:00]", "a [15:00 - 16:00]", "a [ 15:00 –16:00 ]"] {
            check(text, "a", span("15:00", "16:00"));
        }
        check("a [9:00-10:30]", "a", span("09:00", "10:30"));
        for text in ["[16:00-15:00]", "[15:00-15:00]", "[23:00-24:00]", "[15:00-]", "[-15:00]", "[15:00-16:00-17:00]", "[15:00—16:00]"] {
            plain(text);
        }
    }

    #[test]
    fn priorities() {
        check("a [!]", "a", priority(1));
        check("a [!!]", "a", priority(2));
        check("[ !! ] a", "a", priority(2));
        for text in ["a [!!!]", "a [! !]", "a !", "a [!"] {
            plain(text);
        }
    }

    #[test]
    fn time_notices() {
        for (text, before) in [
            ("a [15:00!]", 0), ("a [15:00 !]", 0), ("a [ 15:00! ]", 0), ("a [15:00 !10m]", 10), ("a [15:00!10m]", 10),
            ("a [15:00 !1H30M]", 90), ("a [15:00 !24h]", 1440), ("a [15:00 !120s]", 2), ("a [15:00 !0m]", 0),
        ] {
            check(text, "a", notified(limit("15:00"), before));
        }
        check("a [15:00-16:00!]", "a", notified(span("15:00", "16:00"), 0));
        check("a [15:00 – 16:00 !5m]", "a", notified(span("15:00", "16:00"), 5));
        for text in [
            "[15:00 !25h]", "[15:00 !24h1m]", "[15:00 !90s]", "[15:00 !10]", "[15:00 ! 10m]", "[15:00!!]", "[15:00 !10m!]", "[!15:00]",
            "[15:00!-16:00]", "[16:00-15:00!]", "[25:00!]", "[15:00 !-5m]", "[! 10m]",
        ] {
            plain(text);
        }
    }

    #[test]
    fn countdown_notices() {
        for text in ["a [30m!]", "a [30m !]", "a [ 30M! ]"] {
            check(text, "a", notified(countdown(1800), 0));
        }
        for text in ["a [30m!>12m3s]", "a [30m !>12m3s]", "a [30m>12m3s!]", "a [30m>12m3s !]"] {
            check_timer(text, "a", notified(countdown(1800), 0), 723);
        }
        // Un cronómetro no avisa, y el `!` va una sola vez.
        for text in ["[>!]", "[!>]", "[>5m!]", "[!>5m]", "[30m!!]", "[30m!>5m!]", "[30m>!]", "[30m!>]", "[!30m]", "[30m !10m]", "[25h!]"] {
            plain(text);
        }
    }

    fn categories(names: &[&str]) -> Tags {
        Tags { categories: names.iter().map(|n| n.to_string()).collect(), ..Default::default() }
    }

    fn people(names: &[&str]) -> Tags {
        Tags { people: names.iter().map(|n| n.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn finds_categories() {
        for (text, names) in [
            ("a #trabajo", &["trabajo"][..]), ("#trabajo", &["trabajo"]), ("arreglar #login, ya", &["login"]), ("a #x).", &["x"]), ("¿a #x?!", &["x"]),
            ("a #trabajo/cliente b", &["trabajo/cliente"]), ("a #año-2_b", &["año-2_b"]), ("a #日本", &["日本"]), ("a\u{a0}#x", &["x"]),
            // En su orden, y una vez cada una, como se escribió la primera.
            ("#b #a #B #á", &["b", "a", "á"]),
        ] {
            check(text, &text.replace('\u{a0}', " "), categories(names));
        }
        for text in ["a #12", "a #", "# a", "a ##x", "C#dev", "(#x)", "a #c++", "a #x.y", "a #x/", "a #-x", "a #x]", "a #x[15:00]", "[!]#x", "[b #x]", "«#x»"] {
            plain(text);
        }
        check("C#dev #dev", "C#dev #dev", categories(&["dev"]));
        // Dentro de un enlace o de una persona no cuentan.
        check("a https://a.com/#x", "a https://a.com/#x", Tags { links: vec!["https://a.com/#x".into()], ..Default::default() });
        check("a [@Ana #jefa]", "a @Ana #jefa", people(&["Ana #jefa"]));
        check("[!] #x", "#x", Tags { priority: Some(1), ..categories(&["x"]) });
    }

    /// Se quedan en su sitio del título, sin corchetes.
    #[test]
    fn finds_people() {
        check("Llamar a [@Ana] [15:00] #ventas", "Llamar a @Ana #ventas", Tags { people: people(&["Ana"]).people, ..Tags { time: limit("15:00").time, ..categories(&["ventas"]) } });
        check("[ @ Ana  García ] y [@Luis]", "@Ana García y @Luis", people(&["Ana García", "Luis"]));
        check("[@Ana] y [@ANA]", "@Ana y @ANA", people(&["Ana"]));
        check("Con [@Ana], [@Luis].", "Con @Ana, @Luis.", people(&["Ana", "Luis"]));
        check("a [@Ana][@Luis][!]", "a @Ana @Luis", Tags { priority: Some(1), ..people(&["Ana", "Luis"]) });
        check("a [!][@Ana], b", "a @Ana, b", Tags { priority: Some(1), ..people(&["Ana"]) });
        let long = "ñ".repeat(MAX_NAME);
        check(&format!("[@{long}]"), &format!("@{long}"), people(&[&long]));
        plain(&format!("[@{long}ñ]"));
        // Solo la puntuación de detrás: la de una etiqueta que no es una persona no vale.
        for text in ["@Ana", "a@b.com", "[@]", "[@ ]", "[@!]", "x[@Ana]", "([@Ana])", "[@Ana](x", "[@a[b]", "[@Ana][!].", "[@Ana"] {
            plain(text);
        }
        assert!(parse("[@https://a.com ]").tags.people.is_empty());
        // Escribir el tiempo no las toca, y cuentan para comparar.
        assert_eq!(with_elapsed("a [@Ana][30m] #x", 60), "a [@Ana][30m>1m] #x");
        assert_eq!(identity("a [@Ana] #x"), "a [@Ana] #x");
    }

    #[test]
    fn only_loose_tags_count() {
        for text in ["lista[15:00]", "[15:00](https://a", "a [15:00].", "([15:00])", "x[!][15:00]", "[15:00][!]x", "[[15:00]]", "[15:00][@Ana]x"] {
            assert_eq!(parse(text).tags.time, None, "{text}");
            assert_eq!(parse(text).title, text);
        }
        for text in ["lista[30m]", "[30m](https://a", "[30m].", "x[>]"] {
            assert_eq!(parse(text).tags.timer, None, "{text}");
        }
        check("[15:00][30m]", "", Tags { timer: countdown(1800).timer, ..limit("15:00") });
        check("[!][15:00] a", "a", Tags { priority: Some(1), ..limit("15:00") });
        check("a\t[!]\u{a0}b", "a b", priority(1));
        // Un corchete sin cerrar o sin reconocer no impide ver las que van detrás.
        check("a [ [15:00]", "a [", limit("15:00"));
        check("a [b [!] c] [!!]", "a [b c] [!!]", priority(1));
    }

    #[test]
    fn one_of_each_kind() {
        check("[!] a [!!] b [15:00] [16:00-17:00]", "a [!!] b [16:00-17:00]", Tags { priority: Some(1), ..limit("15:00") });
        check("a [10:00][11:00]", "a [11:00]", limit("10:00"));
    }

    #[test]
    fn title_spaces_and_empty_title() {
        check("  a   [!]   b  ", "a b", priority(1));
        check("[15:00] [!]", "", Tags { priority: Some(1), ..limit("15:00") });
        check("", "", Tags::default());
    }

    #[test]
    fn finds_links() {
        assert_eq!(links_of("a http://a.com y HTTPS://b.com/C?d=1#e"), ["http://a.com", "HTTPS://b.com/C?d=1#e"]);
        assert_eq!(links_of("¿https://a.com/ñ/x?!"), ["https://a.com/ñ/x"]);
        assert_eq!(links_of("(ver https://a.com/x), (https://b.com)."), ["https://a.com/x", "https://b.com"]);
        assert_eq!(links_of("https://es.wikipedia.org/wiki/Ana_(nombre)"), ["https://es.wikipedia.org/wiki/Ana_(nombre)"]);
        assert_eq!(links_of("(https://es.wikipedia.org/wiki/Ana_(nombre))"), ["https://es.wikipedia.org/wiki/Ana_(nombre)"]);
        // Uno dentro de otro es parte del primero.
        assert_eq!(links_of("https://a.com/?u=https://b.com"), ["https://a.com/?u=https://b.com"]);
        for text in ["a https:// b", "https://...", "ftp://a.com", "a.com", "https:/a.com"] {
            assert!(links_of(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn links_go_before_tags() {
        let link = |url: &str| Tags { links: vec![url.into()], ..Default::default() };
        check("a https://a.com/[15:00] b", "a https://a.com/[15:00] b", link("https://a.com/[15:00]"));
        check("a https://a.com/x[ [!]", "a https://a.com/x[", Tags { priority: Some(1), ..link("https://a.com/x[") });
        plain("[15:00]x https:// b");
        // Los enlaces del título son los de `links`, en su orden.
        let parsed = parse("Cita [15:00] https://b.com [!] https://a.com/x.");
        assert_eq!(parsed.title, "Cita https://b.com https://a.com/x.");
        assert_eq!(parsed.tags.links, ["https://b.com", "https://a.com/x"]);
    }

    /// Solo sale lo que hay.
    #[test]
    fn json_shape() {
        let json = |text: &str| serde_json::to_value(parse(text).tags).unwrap();
        assert_eq!(json("nada"), serde_json::json!({}));
        assert_eq!(json("a [9:00]"), serde_json::json!({ "time": { "start": "09:00" } }));
        assert_eq!(
            json("a [15:00-16:00] [!!] https://a.com"),
            serde_json::json!({ "time": { "start": "15:00", "end": "16:00" }, "priority": 2, "links": ["https://a.com"] })
        );
        assert_eq!(json("a #x [@Ana]"), serde_json::json!({ "categories": ["x"], "people": ["Ana"] }));
        assert_eq!(json("a [30m>5m]"), serde_json::json!({ "timer": { "kind": "countdown", "duration": 1800 } }));
        assert_eq!(json("a [>]"), serde_json::json!({ "timer": { "kind": "stopwatch" } }));
        assert_eq!(
            json("a [9:00!] [30m!]"),
            serde_json::json!({ "time": { "start": "09:00", "notifyBefore": 0 }, "timer": { "kind": "countdown", "duration": 1800, "notify": true } })
        );
    }
}
