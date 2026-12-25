//! The committed schemas are the ones the code renders, and none of them
//! changes in a way that breaks a `/v1` client unnoticed
//! (docs/capstone/versioning.md, "Freeze guard").

use super::*;
use crate::versions::VersionsDto;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

fn workspace(path: &str) -> PathBuf {
    let krate = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    krate.join("../..").join(path)
}

/// The files in `dir` are exactly `rendered`; `switch` in the environment
/// writes them instead.
pub(crate) fn assert_committed(dir: &str, switch: &str, rendered: &[(String, String)]) {
    let dir = workspace(dir);
    let files = || fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path());
    if std::env::var_os(switch).is_some() {
        files().for_each(|file| fs::remove_file(file).unwrap());
        for (name, text) in rendered {
            fs::write(dir.join(name), text).unwrap();
        }
    }
    for (name, text) in rendered {
        let file = fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert!(file == *text, "{name} is stale: rerun with {switch}=1");
    }
    assert_eq!(files().count(), rendered.len(), "rerun with {switch}=1");
}

#[test]
fn committed_schemas_are_fresh() {
    assert_committed(
        "bindings/schema",
        "TEKTOMANCER_BLESS_BINDINGS",
        &render().unwrap(),
    );
}

/// The schemas by name, the version family of each, every family's version.
#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    #[serde(skip)]
    schemas: BTreeMap<String, Value>,
    families: BTreeMap<String, String>,
    versions: BTreeMap<String, String>,
}

impl Snapshot {
    fn current() -> Self {
        let all = catalog().unwrap();
        let families = all.iter().map(|e| (e.name.into(), e.family.into()));
        let versions = VersionsDto::current().entries().into_iter();
        let versions = versions.map(|(family, v)| (family.into(), v.to_string()));
        let api = ("api_version".into(), crate::dto::API_VERSION.into());
        Self {
            families: families.collect(),
            versions: versions.chain([api]).collect(),
            schemas: all.into_iter().map(|e| (e.name.into(), e.schema)).collect(),
        }
    }

    /// The schema a definition belongs to: the one named like it, else the
    /// smallest that holds it.
    fn owner<'a>(&'a self, def: &'a str) -> &'a str {
        let size = |(name, schema): (&'a String, &Value)| {
            let defs = schema["$defs"].as_object()?;
            defs.contains_key(def).then_some((defs.len(), name))
        };
        let smallest = self.schemas.iter().filter_map(size).min();
        let own = self.schemas.contains_key(def).then_some(def);
        own.unwrap_or_else(|| smallest.unwrap().1)
    }
}

/// What a client may rely on, each with the place it holds.
type Facts = BTreeSet<(String, String)>;

fn facts(at: &str, schema: &Value, out: &mut Facts) {
    let mut say = |fact| {
        out.insert((at.to_owned(), fact));
    };
    let list = |key: &str| schema[key].as_array().into_iter().flatten().enumerate();
    let mut inner = Vec::new();
    for key in ["type", "format", "const", "$ref"] {
        say(format!("{key} {}", schema[key]));
    }
    list("required").for_each(|(_, name)| say(format!("required {name}")));
    list("enum").for_each(|(_, value)| say(format!("value {value}")));
    for (i, one) in list("prefixItems") {
        say(format!("item {i}"));
        inner.push((i.to_string(), one));
    }
    for (i, one) in list("oneOf").chain(list("anyOf")) {
        // Known by its constant, target, tag or type.
        let mut tags = one["properties"].as_object().into_iter().flatten();
        let known = match (&one["const"], &one["$ref"], tags.next()) {
            (Value::Null, Value::Null, Some((name, tag))) => format!("{name} {}", tag["const"]),
            (Value::Null, Value::Null, None) => format!("{} {i}", one["type"]),
            (value, target, _) => format!("{value} {target}"),
        };
        say(format!("value {known}"));
        inner.extend(one["const"].is_null().then_some((known, one)));
    }
    let properties = schema["properties"].as_object().into_iter().flatten();
    inner.extend(properties.map(|(name, one)| (name.clone(), one)));
    for key in ["items", "additionalProperties"] {
        inner.push((key.to_owned(), &schema[key]));
    }
    for (name, one) in inner.into_iter().filter(|(_, one)| one.is_object()) {
        facts(&format!("{at}/{name}"), one, out);
    }
}

/// The changes that break a client and that no version bump excuses.
/// `open` names the enums a client expects to grow.
fn breaks(old: &Snapshot, new: &Snapshot, open: &[&str]) -> Vec<String> {
    let kept = |schema: &str| {
        let family = &old.families[schema];
        Some(&old.versions[family]) == new.versions.get(family)
    };
    let mut out = Vec::new();
    for (name, was) in old.schemas.iter().filter(|(name, _)| kept(name)) {
        let is = new.schemas.get(name).unwrap_or(&Value::Null);
        let defs = was["$defs"].as_object().into_iter().flatten();
        // A definition nobody refers to any more may go.
        let defs = defs.filter_map(|(def, was)| Some((def, was, is["$defs"].get(def)?)));
        let defs = defs.filter(|(def, ..)| kept(old.owner(def)));
        for (part, was, is) in defs.chain([(name, was, is)]) {
            let (mut had, mut has) = (Facts::new(), Facts::new());
            facts("", was, &mut had);
            facts("", is, &mut has);
            let places: BTreeSet<&String> = had.iter().map(|(at, _)| at).collect();
            let grows = |fact: &str| open.contains(&&**part) && fact.starts_with("value");
            let gained = has.difference(&had);
            let gained = gained.filter(|(at, fact)| places.contains(at) && !grows(fact));
            for (at, fact) in had.difference(&has).chain(gained) {
                out.push(format!("{name}: {part}{at}: {fact}"));
            }
        }
    }
    out
}

/// The open enums of the policy page.
fn open_enums(page: &str) -> Vec<&str> {
    let table = page.split("| Open enum | Fallback |").nth(1).unwrap();
    let rows = table.lines().skip(2).map_while(|l| l.strip_prefix("| `"));
    rows.map(|row| row.split('`').next().unwrap()).collect()
}

#[test]
fn frozen_schemas_keep_their_shape_unless_their_family_is_bumped() {
    let (dir, switch) = (
        "bindings/schema-baseline/v1",
        "TEKTOMANCER_BLESS_SCHEMA_BASELINE",
    );
    let now = Snapshot::current();
    if std::env::var_os(switch).is_some() {
        let file = |name: &str, body| (format!("{name}.json"), pretty(body).unwrap());
        let schemas = now.schemas.iter().map(|(name, schema)| file(name, schema));
        let files: Vec<_> = schemas.chain([file("versions", &json!(now))]).collect();
        return assert_committed(dir, switch, &files);
    }
    let read = |name: &str| -> Value {
        let file = workspace(dir).join(format!("{name}.json"));
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    };
    let mut old: Snapshot = serde_json::from_value(read("versions")).unwrap();
    let names = old.families.keys();
    old.schemas = names.map(|name| (name.clone(), read(name))).collect();
    let page = fs::read_to_string(workspace("docs/capstone/versioning.md")).unwrap();
    let open = open_enums(&page);
    let defined = |name| now.schemas.values().any(|s| s["$defs"].get(name).is_some());
    assert!(open.len() > 10 && open.iter().all(defined), "{open:?}");
    let broken = breaks(&old, &now, &open);
    assert!(broken.is_empty(), "bump, then {switch}=1: {broken:#?}");
}

/// Each edit of a small schema breaks clients or does not.
#[test]
fn the_freeze_guard_sees_breaking_changes() {
    let body = json!({
        "type": "object",
        "required": ["id"],
        "properties": {
            "id": { "type": "string" },
            "n": { "type": "integer", "format": "uint32" },
            "kind": { "$ref": "#/$defs/Kind" },
            "tags": { "type": "object", "additionalProperties": { "type": "string" } },
            "at": { "type": "array", "prefixItems": [{ "type": "number" }] },
        },
        "$defs": {
            "Kind": { "oneOf": [{ "const": "a" }, { "const": "b" }] },
            "Open": { "oneOf": [{ "const": "a" }, { "$ref": "#/$defs/Kind" }] },
        },
    });
    let snapshot = |schema: &Value, version: &str| Snapshot {
        schemas: [("Body".into(), schema.clone())].into(),
        families: [("Body".into(), "f".into())].into(),
        versions: [("f".into(), version.into())].into(),
    };
    let old = snapshot(&body, "1");
    let edits = r##"
        passes /additionalProperties true
        passes /properties/new {"type":"object","required":["x"]}
        passes /$defs/New {"enum":["x"]}
        passes /$defs/Open/oneOf/2 {"const":"c"}
        breaks /$defs/Kind/oneOf/2 {"const":"c"}
        breaks /$defs/Kind/oneOf/1 {"const":"a"}
        breaks /$defs/Open/oneOf/1 {"type":"null"}
        breaks /required/1 "n"
        breaks /properties/id {"type":["string","null"]}
        breaks /properties/n/format "uint64"
        breaks /properties/n {"type":"integer"}
        breaks /properties/kind/$ref "#/$defs/Open"
        breaks /properties/tags/additionalProperties true
        breaks /properties/at/prefixItems/1 {"type":"number"}
        breaks /properties {}
    "##;
    for edit in edits.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let [verdict, at, value] = edit.splitn(3, ' ').collect::<Vec<_>>()[..] else {
            panic!("{edit}")
        };
        let mut edited = body.clone();
        let (parent, key) = at.rsplit_once('/').unwrap();
        let value: Value = serde_json::from_str(value).unwrap();
        match edited.pointer_mut(parent).unwrap() {
            Value::Array(list) => drop(list.splice(key.parse::<usize>().unwrap().., [value])),
            parent => parent[key] = value,
        }
        let found = breaks(&old, &snapshot(&edited, "1"), &["Open"]);
        assert_eq!(found.is_empty(), verdict == "passes", "{edit}: {found:?}");
        let excused = breaks(&old, &snapshot(&edited, "2"), &["Open"]);
        assert!(excused.is_empty(), "{edit}");
    }
    // A shared definition is excused by the family of the schema it is from.
    let mut both = old;
    both.schemas.insert("Kind".into(), json!({}));
    both.families.insert("Kind".into(), "g".into());
    both.versions.insert("g".into(), "1".into());
    let mut new = both.clone();
    let kind = new.schemas.get_mut("Body").unwrap();
    kind["$defs"]["Kind"]["oneOf"][0]["const"] = json!("z");
    assert_eq!(breaks(&both, &new, &[]).len(), 2);
    new.versions.insert("g".into(), "2".into());
    assert_eq!(breaks(&both, &new, &[]), [""; 0]);
}

/// A field added in a minor release must pass a strict validator, so only
/// bodies clients post are closed.
#[test]
fn response_schemas_are_open() {
    for e in catalog().unwrap() {
        let (text, closed) = (e.schema.to_string(), "\"additionalProperties\":false");
        let posted = e.routes.iter().any(|r| r.contains("(request)"));
        assert_eq!(text.contains(closed), posted, "{}", e.name);
    }
}
