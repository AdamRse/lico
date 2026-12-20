//! `LaunchSpec` (what to execute) and `CommandTemplate` (user/profile command with `{placeholders}`).
//! Templates are rendered per argument, never through a shell: a value with spaces stays one argument.
//! Syntax: `{name}` is replaced, `{{` and `}}` are literal braces, unknown names are errors.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::error::TemplateError;

/// Values available to a template (`rom`, `core`, `game_dir`...).
pub type TemplateVars = BTreeMap<String, String>;

/// A fully resolved process to start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    /// Extra environment variables (added to the inherited environment).
    pub env: BTreeMap<String, String>,
    pub working_dir: Option<PathBuf>,
}

impl LaunchSpec {
    /// Creates a spec with no args, env nor working dir.
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            ..Self::default()
        }
    }

    /// Appends one argument (builder style).
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }
}

/// A command with placeholders, as written in config (emulator profile, native game...).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandTemplate {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub working_dir: Option<String>,
}

impl CommandTemplate {
    /// Checks the syntax and that every placeholder is in `known`, without rendering.
    /// Used to validate config at load time.
    pub fn validate(&self, known: &[&str]) -> Result<(), TemplateError> {
        let vars: TemplateVars = known
            .iter()
            .map(|k| ((*k).to_owned(), String::new()))
            .collect();
        self.render_with(&vars, false).map(|_| ())
    }

    /// Renders every field with `vars`.
    pub fn render(&self, vars: &TemplateVars) -> Result<LaunchSpec, TemplateError> {
        self.render_with(vars, true)
    }

    fn render_with(
        &self,
        vars: &TemplateVars,
        check_program: bool,
    ) -> Result<LaunchSpec, TemplateError> {
        let program = render_str(&self.program, vars)?;
        if self.program.trim().is_empty() || (check_program && program.trim().is_empty()) {
            return Err(TemplateError::EmptyProgram);
        }
        let args = self
            .args
            .iter()
            .map(|a| render_str(a, vars))
            .collect::<Result<_, _>>()?;
        let env = self
            .env
            .iter()
            .map(|(k, v)| Ok((k.clone(), render_str(v, vars)?)))
            .collect::<Result<_, TemplateError>>()?;
        let working_dir = match &self.working_dir {
            Some(dir) => Some(PathBuf::from(render_str(dir, vars)?)),
            None => None,
        };
        Ok(LaunchSpec {
            program,
            args,
            env,
            working_dir,
        })
    }
}

/// Renders one template string.
fn render_str(template: &str, vars: &TemplateVars) -> Result<String, TemplateError> {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(ch) => name.push(ch),
                        None => return Err(TemplateError::Unclosed(template.to_owned())),
                    }
                }
                let name = name.trim();
                if name.is_empty() {
                    return Err(TemplateError::EmptyPlaceholder(template.to_owned()));
                }
                let value = vars
                    .get(name)
                    .ok_or_else(|| TemplateError::UnknownPlaceholder(name.to_owned()))?;
                out.push_str(value);
            }
            '}' => return Err(TemplateError::Unmatched(template.to_owned())),
            _ => out.push(c),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> TemplateVars {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn template(program: &str, args: &[&str]) -> CommandTemplate {
        CommandTemplate {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            ..CommandTemplate::default()
        }
    }

    #[test]
    fn renders_placeholders_per_argument() {
        let t = template("retroarch", &["-L", "{core}", "{rom}"]);
        let spec = t
            .render(&vars(&[
                ("core", "snes9x"),
                ("rom", "/roms/Super Game.sfc"),
            ]))
            .unwrap();
        assert_eq!(spec.program, "retroarch");
        assert_eq!(spec.args, vec!["-L", "snes9x", "/roms/Super Game.sfc"]);
    }

    #[test]
    fn renders_env_and_working_dir() {
        let mut t = template("./game", &[]);
        t.env.insert("WINEPREFIX".into(), "{game_dir}/pfx".into());
        t.working_dir = Some("{game_dir}".into());
        let spec = t.render(&vars(&[("game_dir", "/games/x")])).unwrap();
        assert_eq!(spec.env["WINEPREFIX"], "/games/x/pfx");
        assert_eq!(spec.working_dir, Some(PathBuf::from("/games/x")));
    }

    #[test]
    fn mixes_text_placeholders_and_escaped_braces() {
        let t = template("x", &["--file={ rom }", "{{literal}}"]);
        let spec = t.render(&vars(&[("rom", "a.iso")])).unwrap();
        assert_eq!(spec.args, vec!["--file=a.iso", "{literal}"]);
    }

    #[test]
    fn reports_syntax_errors() {
        let v = vars(&[]);
        let err = |arg: &str| template("x", &[arg]).render(&v).unwrap_err();
        assert_eq!(err("{rom"), TemplateError::Unclosed("{rom".into()));
        assert_eq!(err("rom}"), TemplateError::Unmatched("rom}".into()));
        assert_eq!(err("{ }"), TemplateError::EmptyPlaceholder("{ }".into()));
        assert_eq!(
            err("{rom}"),
            TemplateError::UnknownPlaceholder("rom".into())
        );
    }

    #[test]
    fn rejects_empty_program() {
        assert_eq!(
            template(" ", &[]).render(&vars(&[])),
            Err(TemplateError::EmptyProgram)
        );
        let t = template("{emu}", &[]);
        assert_eq!(
            t.render(&vars(&[("emu", "")])),
            Err(TemplateError::EmptyProgram)
        );
    }

    #[test]
    fn validate_checks_names_without_values() {
        let t = template("{emu}", &["{rom}"]);
        assert!(t.validate(&["emu", "rom"]).is_ok());
        assert_eq!(
            t.validate(&["emu"]),
            Err(TemplateError::UnknownPlaceholder("rom".into()))
        );
    }

    #[test]
    fn launch_spec_builder() {
        let spec = LaunchSpec::new("steam").arg("-silent");
        assert_eq!(spec.args, vec!["-silent"]);
    }
}
