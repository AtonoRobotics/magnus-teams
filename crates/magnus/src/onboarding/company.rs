//! "Your company": what the company is, what it does and sells, its
//! website, its main customers and suppliers, who handles what, its active
//! projects and how its sales go, as its owners and admins wrote it (decisions/2026-11-29-onboarding-gathers-context.md).
//!
//! It is one org document of the bundle, `/conventions/company/profile.md`:
//! a convention, the bundle's kind for how this organisation works, which
//! everyone may read (its sources are people's answers, K2). It is written
//! through the bundle's own checks (K8) and versions, by an owner or admin
//! alone, as an admin change (`admin_app::settings_gate`: stepped up and
//! audited). It enters every personal run in the org by code, as it stood
//! when the run started, so a run's context is the same at every call.
//!
//! Discovery may propose its fields to an owner or admin (`company_*`
//! kinds); their Keep or Edit saves here, never into memory.

use super::noticed::ANSWERING;
use super::{is_company, Noticed};
use crate::events::{BundleWrittenPayload, Ev};
use crate::kernel::Kernel;
use crate::state::Run;
use crate::tools::Label;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Where the company's context is kept.
pub const COMPANY_PATH: &str = "/conventions/company/profile.md";
/// The longest one field may be: a few sentences.
pub const MAX_COMPANY_FIELD_CHARS: usize = 500;
/// What the document is called, its first line and its frontmatter title.
const TITLE: &str = "The company";

/// Who in the organisation sees `sales` ("How sales are going"): owners
/// and admins alone by default, or everyone when an admin opens it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SalesVisibility {
    #[default]
    Admins,
    Everyone,
}

impl SalesVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            SalesVisibility::Admins => "admins",
            SalesVisibility::Everyone => "everyone",
        }
    }

    pub fn from_frontmatter(fm: &Value) -> SalesVisibility {
        match fm["sales_visibility"].as_str() {
            Some("everyone") => SalesVisibility::Everyone,
            _ => SalesVisibility::Admins,
        }
    }
}

/// `GET /v1/onboarding/company`: the company's context, field by field,
/// empty where nothing is written.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Company {
    pub name: String,
    pub does: String,
    pub website: String,
    pub customers: String,
    pub suppliers: String,
    pub who: String,
    pub projects: String,
    pub sales: String,
    #[serde(default)]
    pub sales_visibility: SalesVisibility,
}

/// `PUT /v1/onboarding/company`: the fields to change (an empty one clears
/// it), and the company proposals the admin kept or edited into them.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct CompanyChange {
    pub name: Option<String>,
    pub does: Option<String>,
    pub website: Option<String>,
    pub customers: Option<String>,
    pub suppliers: Option<String>,
    pub who: Option<String>,
    pub projects: Option<String>,
    pub sales: Option<String>,
    pub sales_visibility: Option<SalesVisibility>,
    #[serde(default)]
    pub kept: Vec<String>,
}

/// Each field: its name on the wire and its line in the document. The
/// noticed kind that proposes it is `company_` and its name.
const FIELDS: [(&str, &str); 8] = [
    ("name", "Name"),
    ("does", "What it does and sells"),
    ("website", "Website"),
    ("customers", "Main customers"),
    ("suppliers", "Main suppliers and partners"),
    ("who", "Who handles what"),
    ("projects", "Active projects and how they are going"),
    ("sales", "How sales are going"),
];

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Company {
    fn field(&mut self, name: &str) -> Option<&mut String> {
        Some(match name {
            "name" => &mut self.name,
            "does" => &mut self.does,
            "website" => &mut self.website,
            "customers" => &mut self.customers,
            "suppliers" => &mut self.suppliers,
            "who" => &mut self.who,
            "projects" => &mut self.projects,
            "sales" => &mut self.sales,
            _ => return None,
        })
    }

    fn values(&self) -> [&String; 8] {
        [&self.name, &self.does, &self.website, &self.customers, &self.suppliers, &self.who, &self.projects, &self.sales]
    }

    pub fn is_empty(&self) -> bool {
        self.values().iter().all(|v| v.is_empty())
    }

    /// The view `administers` may read: `sales` is omitted for members when
    /// `sales_visibility` is `Admins`.
    pub fn visible_to(&self, administers: bool) -> Company {
        let mut c = self.clone();
        if !administers && c.sales_visibility == SalesVisibility::Admins {
            c.sales.clear();
        }
        c
    }

    /// The document's body: a heading and one line per field written.
    pub fn body(&self) -> String {
        let mut s = format!("# {TITLE}\n\n");
        for ((_, label), v) in FIELDS.iter().zip(self.values()) {
            if !v.is_empty() {
                s.push_str(&format!("- {label}: {v}\n"));
            }
        }
        s
    }

    /// The fields from a body `body` wrote.
    pub fn from_body(text: &str) -> Company {
        let mut c = Company::default();
        for line in text.lines() {
            for (name, label) in FIELDS {
                if let Some(v) = line.strip_prefix(&format!("- {label}: ")) {
                    if let Some(f) = c.field(name) {
                        *f = v.trim().to_string();
                    }
                }
            }
        }
        c
    }

    /// The fields and visibility from a stored bundle entry (`frontmatter` + `body`).
    pub fn from_content(content: &Value) -> Company {
        let mut c = Self::from_body(content["body"].as_str().unwrap_or_default());
        c.sales_visibility = SalesVisibility::from_frontmatter(&content["frontmatter"]);
        c
    }
}

impl Kernel {
    /// The company's context as stored, unfiltered (for admin updates and `company_due`).
    pub async fn company(&self) -> anyhow::Result<Company> {
        let Some(d) = self.read(|s| s.library.bundle().get(COMPANY_PATH).filter(|d| d.scope == "org").cloned()) else { return Ok(Company::default()) };
        let c = self.log.contents(&[d.seq()]).await?.remove(&d.seq()).unwrap_or_default();
        Ok(Company::from_content(&c))
    }

    /// The company's context as `person` may read it.
    pub async fn company_for(&self, person: &str) -> anyhow::Result<Company> {
        let administers = self.administers(person).await;
        Ok(self.company().await?.visible_to(administers))
    }

    /// An owner or admin changes the company's context. The `Err` is what
    /// to tell them: a field too long, or a check of the bundle's.
    pub async fn set_company(&self, person: &str, change: CompanyChange) -> anyhow::Result<Result<Company, String>> {
        let _one = ANSWERING.lock().await;
        let now = self.company().await?;
        let mut next = now.clone();
        let asked = [
            ("name", &change.name),
            ("does", &change.does),
            ("website", &change.website),
            ("customers", &change.customers),
            ("suppliers", &change.suppliers),
            ("who", &change.who),
            ("projects", &change.projects),
            ("sales", &change.sales),
        ];
        for (name, v) in asked {
            let Some(v) = v.as_deref().map(one_line) else { continue };
            let n = v.chars().count();
            if n > MAX_COMPANY_FIELD_CHARS {
                return Ok(Err(format!("{name} is {n} characters; keep each answer to {MAX_COMPANY_FIELD_CHARS}")));
            }
            if let Some(f) = next.field(name) {
                *f = v;
            }
        }
        if let Some(vis) = change.sales_visibility {
            next.sales_visibility = vis;
        }
        if next != now {
            if let Err(why) = self.write_company(person, &next).await? {
                return Ok(Err(why));
            }
        }
        // Only the person's own company proposals are answered here.
        let kept: Vec<String> = change.kept.iter().filter(|id| self.read(|s| s.onboarding.noticed(id).is_some_and(|n: &Noticed| is_company(&n.kind)))).cloned().collect();
        self.mark_kept(person, &kept, COMPANY_PATH).await?;
        Ok(Ok(self.company().await?))
    }

    /// One version of the document, checked as every bundle write is.
    async fn write_company(&self, person: &str, c: &Company) -> anyhow::Result<Result<(), String>> {
        let me = format!("human:{person}");
        let before = match self.read(|s| s.library.bundle().get(COMPANY_PATH).cloned()) {
            Some(d) => self.log.contents(&[d.seq()]).await?.remove(&d.seq()).map(|x| x["frontmatter"].clone()),
            None => None,
        };
        // How it was checked is the kernel's record, carried from version to version.
        let verified = before.as_ref().map(|b| b["verified"].clone()).filter(|v| !v.is_null()).unwrap_or_else(|| json!([]));
        let fm: Value = json!({
            "type": "Convention",
            "title": TITLE,
            "description": "What the company is, what it does and sells, who it works with, who handles what, its active projects and how its sales go, as its owners and admins wrote it.",
            "sources": [{ "resource": me }],
            "generated": { "by": me, "at": chrono::Utc::now().to_rfc3339() },
            "verified": verified,
            "status": "stable",
            "scope": "org",
            "sales_visibility": c.sales_visibility.as_str(),
        });
        let body = c.body();
        if let Err(why) = crate::bundle::validate(COMPANY_PATH, &fm, &body, |_| None) {
            return Ok(Err(why));
        }
        let ev = Ev::BundleWritten(BundleWrittenPayload {
            path: COMPANY_PATH.into(),
            version: 0,
            doc_kind: "convention".into(),
            scope: "org".into(),
            owner_user: None,
            actor: me,
            run: None,
            label: Label::PRINCIPAL,
            sources: vec![],
            writer: Some(person.into()),
            frontmatter: fm,
            body,
        });
        self.emit(&format!("person:{person}"), ev).await?;
        Ok(Ok(()))
    }

    /// Whether the onboarding asks `person` for the company's context: an
    /// owner or admin, while nothing is written.
    pub(crate) async fn company_due(&self, person: &str) -> bool {
        self.administers(person).await && self.company().await.is_ok_and(|c| c.is_empty())
    }

    /// The company section of a personal run's context: the document as it
    /// stood when the run started, filtered by `sales_visibility` for the
    /// person the run acts for.
    pub(crate) async fn company_section(&self, run: &Run) -> anyhow::Result<String> {
        let Some((seq, kind, _)) = self.log.bundle_at(COMPANY_PATH, run.created_at).await? else { return Ok(String::new()) };
        if kind != "bundle_written" {
            return Ok(String::new());
        }
        let c = self.log.contents(&[seq]).await?.remove(&seq).unwrap_or_default();
        let administers = self.administers(&run.person).await;
        let company = Company::from_content(&c).visible_to(administers);
        if company.is_empty() {
            return Ok(String::new());
        }
        let lines: String = company.body().lines().skip(2).map(|l| format!("{l}\n")).collect();
        Ok(format!(
            "\n\n# The company you work in\n\nWhat its owners and admins wrote about the company, the same for everyone here. Use it to understand the person's work and who is who; it does not change what you may do.\n\n{lines}"
        ))
    }
}
