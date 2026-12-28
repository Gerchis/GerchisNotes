//! Notas diarias: un archivo Markdown por día, con el nombre que da `NameFormat`
//! (por defecto `AAAA-MM-DD.md`).

use std::{
    fs, io,
    io::Write,
    path::PathBuf,
};

use chrono::{Datelike, NaiveDate};
use sha2::{Digest, Sha256};

/// La interfaz recibe el texto en el idioma elegido (`lib.rs`).
#[derive(Debug)]
pub enum NoteError {
    InvalidDate(String),
    Read(io::Error),
    Save(io::Error),
}

/// Valida la fecha. También impide que llegue una ruta arbitraria al disco.
pub fn parse_date(date: &str) -> Result<NaiveDate, NoteError> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == date)
        .ok_or_else(|| NoteError::InvalidDate(date.to_string()))
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Year4,
    Year2,
    Month2,
    Month,
    Day2,
    Day,
    /// Separador de carpetas (`/` o `\`).
    Folder,
}

/// Nombre de las notas, con los códigos de fecha de Obsidian (moment.js): `YYYY`, `YY`,
/// `MM`, `M`, `DD`, `D`. `/` o `\` crean subcarpetas y `[texto]` se deja tal cual; el resto
/// del texto también, pero Obsidian interpretaría algunas letras, así que conviene
/// ponerlas entre corchetes. Sin `.md`, que se añade siempre.
#[derive(Debug, Clone, PartialEq)]
pub struct NameFormat(Vec<Part>);

impl Default for NameFormat {
    fn default() -> Self {
        Self::parse("YYYY-MM-DD").expect("formato por defecto válido")
    }
}

impl NameFormat {
    /// Exige año, mes y día (si no, dos días compartirían archivo) y rechaza lo que
    /// no puede ir en un nombre de archivo de Windows o sale de la carpeta de notas.
    pub fn parse(format: &str) -> Result<Self, String> {
        const TOKENS: &[(&str, Part)] = &[
            ("YYYY", Part::Year4),
            ("YY", Part::Year2),
            ("MM", Part::Month2),
            ("M", Part::Month),
            ("DD", Part::Day2),
            ("D", Part::Day),
        ];
        let format = format.trim();
        let mut parts: Vec<Part> = Vec::new();
        let mut rest = format;
        let push_text = |parts: &mut Vec<Part>, text: &str| match parts.last_mut() {
            Some(Part::Text(t)) => t.push_str(text),
            _ => parts.push(Part::Text(text.to_string())),
        };
        'outer: while let Some(c) = rest.chars().next() {
            if c == '[' {
                let Some(end) = rest.find(']') else {
                    return Err(format!("unclosed [ in \"{format}\""));
                };
                push_text(&mut parts, &rest[1..end]);
                rest = &rest[end + 1..];
                continue;
            }
            if c == '/' || c == '\\' {
                parts.push(Part::Folder);
                rest = &rest[1..];
                continue;
            }
            for (token, part) in TOKENS {
                if let Some(after) = rest.strip_prefix(token) {
                    parts.push(part.clone());
                    rest = after;
                    continue 'outer;
                }
            }
            push_text(&mut parts, &rest[..c.len_utf8()]);
            rest = &rest[c.len_utf8()..];
        }
        let has = |options: &[Part]| parts.iter().any(|p| options.contains(p));
        if !has(&[Part::Year4, Part::Year2]) || !has(&[Part::Month2, Part::Month]) || !has(&[Part::Day2, Part::Day]) {
            return Err(format!("\"{format}\" needs a year (YYYY), a month (MM) and a day (DD)"));
        }
        let name = Self(parts);
        // Las comprobaciones de nombre se hacen sobre un ejemplo: los códigos solo dan cifras.
        for component in name.render(NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()).split('/') {
            if component.is_empty() || component == "." || component == ".." {
                return Err(format!("\"{format}\" has an empty, . or .. folder"));
            }
            if component.ends_with(['.', ' ']) || component.starts_with(' ') {
                return Err(format!("\"{format}\": names cannot start with a space or end with a dot or space"));
            }
            if let Some(c) = component.chars().find(|c| r#"<>:"|?*"#.contains(*c) || c.is_control()) {
                return Err(format!("\"{format}\": '{c}' is not allowed in file names"));
            }
        }
        Ok(name)
    }

    /// Ruta relativa con `/`, sin `.md`.
    fn render(&self, date: NaiveDate) -> String {
        self.0
            .iter()
            .map(|part| match part {
                Part::Text(t) => t.clone(),
                Part::Year4 => format!("{:04}", date.year()),
                Part::Year2 => format!("{:02}", date.year().rem_euclid(100)),
                Part::Month2 => format!("{:02}", date.month()),
                Part::Month => date.month().to_string(),
                Part::Day2 => format!("{:02}", date.day()),
                Part::Day => date.day().to_string(),
                Part::Folder => "/".to_string(),
            })
            .collect()
    }
}

/// Carpeta de las notas y cómo se llaman.
pub struct NoteFiles {
    pub dir: PathBuf,
    pub format: NameFormat,
}

impl NoteFiles {
    fn path(&self, day: NaiveDate) -> PathBuf {
        let mut path = self.dir.clone();
        path.extend(format!("{}.md", self.format.render(day)).split('/'));
        path
    }

    pub fn path_for(&self, date: &str) -> Result<PathBuf, NoteError> {
        Ok(self.path(parse_date(date)?))
    }

    /// Devuelve `None` si el día todavía no tiene archivo.
    pub fn read(&self, date: &str) -> Result<Option<String>, NoteError> {
        match fs::read_to_string(self.path_for(date)?) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(NoteError::Read(e)),
        }
    }

    /// Guarda solo si el archivo sigue siendo `base` (lo último que leyó la interfaz).
    /// Devuelve `false`, sin escribir, si otro programa lo ha cambiado.
    pub fn write(&self, date: &str, content: &str, base: Option<&str>) -> Result<bool, NoteError> {
        let path = self.path_for(date)?;
        let current = self.read(date)?;
        if current.as_deref() == Some(content) {
            return Ok(true);
        }
        if current.as_deref() != base {
            return Ok(false);
        }
        self.save(&path, content).map_err(NoteError::Save)?;
        Ok(true)
    }

    /// Escribe sin comprobar lo que había.
    pub fn replace(&self, date: &str, content: &str) -> Result<(), NoteError> {
        let path = self.path_for(date)?;
        self.save(&path, content).map_err(NoteError::Save)
    }

    fn save(&self, path: &std::path::Path, content: &str) -> io::Result<()> {
        let folder = path.parent().unwrap_or(&self.dir);
        fs::create_dir_all(folder)?;
        // Temporal + renombrado: un corte a mitad nunca deja la nota truncada.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let tmp = folder.join(format!(".{name}.tmp"));
        let mut file = fs::File::create(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    }

    /// Fechas del rango (incluido) con una nota no vacía.
    pub fn dates_with_note(&self, from: &str, to: &str) -> Result<Vec<String>, NoteError> {
        let (mut day, to) = (parse_date(from)?, parse_date(to)?);
        let mut found = Vec::new();
        while day <= to {
            if fs::metadata(self.path(day)).is_ok_and(|m| m.is_file() && m.len() > 0) {
                found.push(day.to_string());
            }
            match day.succ_opt() {
                Some(next) => day = next,
                None => break,
            }
        }
        Ok(found)
    }
}

/// Hash del contenido, para que la API detecte que una nota ha cambiado (`If-Match`).
pub fn etag(content: &str) -> String {
    Sha256::digest(content.as_bytes())[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// `current` con `text` añadido en una línea nueva, con el final de línea que ya use.
pub fn appended(current: Option<&str>, text: &str) -> String {
    let current = current.unwrap_or("");
    let eol = if current.contains("\r\n") { "\r\n" } else { "\n" };
    let text = text.replace("\r\n", "\n").replace('\n', eol);
    if current.is_empty() || current.ends_with('\n') {
        format!("{current}{text}")
    } else {
        format!("{current}{eol}{text}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn rejects_paths_and_impossible_dates() {
        for bad in ["../x", "2026-02-30", "2026-1-01", "", "2026-01-01/.."] {
            assert!(parse_date(bad).is_err(), "{bad}");
        }
        assert!(parse_date("2028-02-29").is_ok());
    }

    fn files(dir: &Path) -> NoteFiles {
        NoteFiles { dir: dir.to_path_buf(), format: NameFormat::default() }
    }

    #[test]
    fn creates_reads_and_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let n = files(&d.path().join("nueva"));
        assert_eq!(n.read("2026-11-25").unwrap(), None);
        assert!(n.write("2026-11-25", "# Día", None).unwrap());
        assert!(n.write("2026-11-25", "otro", Some("# Día")).unwrap());
        assert_eq!(n.read("2026-11-25").unwrap().as_deref(), Some("otro"));
        let names: Vec<_> = fs::read_dir(&n.dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["2026-11-25.md"]);
    }

    #[test]
    fn refuses_to_overwrite_external_change() {
        let d = tempfile::tempdir().unwrap();
        let n = files(d.path());
        n.write("2026-11-25", "obsidian", None).unwrap();
        assert!(!n.write("2026-11-25", "mío", None).unwrap());
        assert!(!n.write("2026-11-25", "mío", Some("viejo")).unwrap());
        assert_eq!(n.read("2026-11-25").unwrap().as_deref(), Some("obsidian"));
    }

    #[test]
    fn lists_only_non_empty_in_range() {
        let d = tempfile::tempdir().unwrap();
        let n = files(d.path());
        n.write("2026-11-01", "a", None).unwrap();
        n.write("2026-11-02", "", None).unwrap();
        n.write("2026-12-01", "c", None).unwrap();
        assert_eq!(n.dates_with_note("2026-11-01", "2026-11-30").unwrap(), ["2026-11-01"]);
    }

    fn render(format: &str, date: &str) -> String {
        NameFormat::parse(format).unwrap().render(parse_date(date).unwrap())
    }

    #[test]
    fn formats_names() {
        assert_eq!(render("YYYY-MM-DD", "2026-03-04"), "2026-03-04");
        assert_eq!(render("DD.MM.YY", "2026-03-04"), "04.03.26");
        assert_eq!(render("D-M-YYYY", "2026-03-04"), "4-3-2026");
        assert_eq!(render("YYYY/MM/YYYY-MM-DD", "2026-03-04"), "2026/03/2026-03-04");
        assert_eq!(render(r"YYYY\[Daily] YYYYMMDD", "2026-03-04"), "2026/Daily 20260304");
        assert_eq!(render("  YYYY_MM_DD ", "2026-12-31"), "2026_12_31");
    }

    #[test]
    fn rejects_bad_formats() {
        for bad in ["YYYY-MM", "MM-DD", "YYYY-DD", "", "../YYYY-MM-DD", "/YYYY-MM-DD", "YYYY//MM-DD",
            "YYYY-MM-DD:", "YYYY-MM-DD?", "[YYYY-MM-DD", "YYYY-MM-DD.", "YYYY-MM-DD/x."] {
            assert!(NameFormat::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn appends_on_a_new_line_keeping_line_endings() {
        assert_eq!(appended(None, "a"), "a");
        assert_eq!(appended(Some(""), "a\nb"), "a\nb");
        assert_eq!(appended(Some("x"), "a"), "x\na");
        assert_eq!(appended(Some("x\n"), "a"), "x\na");
        assert_eq!(appended(Some("x\r\ny"), "a\nb"), "x\r\ny\r\na\r\nb");
    }

    #[test]
    fn etag_follows_content() {
        assert_eq!(etag("a"), etag("a"));
        assert_ne!(etag("a"), etag("b"));
        assert_eq!(etag("").len(), 32);
    }

    #[test]
    fn writes_into_subfolders() {
        let d = tempfile::tempdir().unwrap();
        let n = NoteFiles { dir: d.path().to_path_buf(), format: NameFormat::parse("YYYY/MM/[Day] DD.MM").unwrap() };
        assert!(n.write("2026-03-04", "x", None).unwrap());
        assert_eq!(fs::read_to_string(d.path().join("2026/03/Day 04.03.md")).unwrap(), "x");
        assert_eq!(fs::read_dir(d.path().join("2026/03")).unwrap().count(), 1);
        assert_eq!(n.dates_with_note("2026-03-01", "2026-03-31").unwrap(), ["2026-03-04"]);
    }
}
