use super::*;
use serde_json::json;

const SOURCE: &str = r#"{ "name": "Thieves' Cant", "speed": 30, "none": null, "dice": "1d8 + 3",
    "cr": " 0.125", "purse": { "gp": 5, "sp": 2 }, "tags": ["a", "b"], "empty": "",
    "saves": [{ "of": "STR", "good": true }, { "of": "DEX", "good": false }] }"#;

/// The `left | right` lines of a table.
fn rows(table: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = table.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.map(|line| line.split_once(" | ").unwrap())
}

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

/// A mapping file whose fields are replaced by those of `edit`.
fn file(edit: &str) -> String {
    let mut file = json!({ "format": "tektomancer-sheet-mapping", "version": 1, "name": "t",
        "base": "empty", "tables": { "coin": { "gp": "gold", "2": "two" },
            "same": { "gp": "x", "sp": "x" }, "odd": { "gp": 1 } } });
    let edit = read(&format!("{{{edit}}}")).as_object().unwrap().clone();
    file.as_object_mut().unwrap().extend(edit);
    file.to_string()
}

/// What the mapping of `edit` makes of the source.
fn mapped(edit: &str) -> Result<Value, String> {
    let mapping = SheetMapping::parse(&file(edit)).unwrap();
    mapping.apply(&read(SOURCE))
}

/// What one rule writes at `/out`. A rule that only converts the value at a
/// place is written `/place {conversion}`.
fn written(rule: &str) -> Result<Value, String> {
    let short = rule.split_once(' ').filter(|_| rule.starts_with('/'));
    let long = short.map(|(from, op)| format!(r#""from":"{from}","convert":[{op}]"#));
    let rule = long.as_deref().unwrap_or(rule);
    let out = mapped(&format!(r#""rules": [{{ "to": "/out", {rule} }}]"#));
    out.map(|mut out| out["out"].take())
}

#[test]
fn a_rule_writes_one_value() {
    let rules = r#"
        "from":"/speed" | 30
        "const":{"a":[1]} | {"a":[1]}
        "template":"{/name}, {/speed} ft{/none} {{}}" | "Thieves' Cant, 30 ft {}"
        "from":"/absent","optional":true,"default":"n/a" | "n/a"
        "from":"/none","optional":true,"default":10 | 10
        "from":"/none","optional":true | null
        "from":"/none","fields":[{"to":"/g","from":"/gp"}] | null
        "from":"/purse","fields":[{"to":"/g","from":"/gp"}] | {"g":5}
        "from":"/saves","where":{"/good":true},"fields":[{"to":"/k","from":"/of"}] | [{"k":"STR"}]
        /speed {"op":"scale","factor":0.3048,"round":1} | 9.1
        /speed {"op":"scale","factor":0.3048,"round":0} | 9
        /speed {"op":"scale","factor":0.5,"offset":1} | 16.0
        /speed {"op":"format","pattern":"{} ft."} | "30 ft."
        /speed {"op":"to_string"} | "30"
        /speed {"op":"to_number"} | 30
        /cr {"op":"to_number"} | 0.125
        /purse/sp {"op":"table","table":"coin"} | "two"
        /name {"op":"table","table":"coin","unknown":"null"} | null
        /speed {"op":"table","table":"coin","unknown":"keep"} | 30
        /purse {"op":"keys","table":"coin","unknown":"keep"} | {"gold":5,"sp":2}
        /purse {"op":"keys","table":"coin","unknown":"null"} | {"gold":5}
        /name {"op":"case","to":"kebab"} | "thieves-cant"
        /dice {"op":"case","to":"snake"} | "1d8_3"
        /name {"op":"case","to":"lower"} | "thieves' cant"
        /name {"op":"case","to":"upper"} | "THIEVES' CANT"
        /tags/0 {"op":"case","to":"title"} | "A"
        /dice {"op":"replace","find":" ","with":""} | "1d8+3"
        /dice {"op":"split","sep":" + "} | ["1d8","3"]
        /empty {"op":"split","sep":","} | []
        /tags {"op":"join","sep":", "} | "a, b"
        /tags {"op":"each","convert":[{"op":"case","to":"upper"}]} | ["A","B"]
        /none {"op":"case","to":"upper"} | null
    "#;
    for (rule, value) in rows(rules) {
        assert_eq!(written(rule), Ok(read(value)), "{rule}");
    }
}

/// A refusal names the rule and what it met.
#[test]
fn a_rule_that_does_not_fit_says_why() {
    let rules = r#"
        "from":"/absent" | rules[0]: the source has nothing at "/absent"
        "template":"{/absent}" | rules[0]: the source has nothing at "/absent"
        "template":"{/purse}" | template placeholder "/purse" is a object
        "from":"/speed","fields":[{"to":"/a","const":1}] | the source is a number
        "from":"/purse","where":{},"fields":[{"to":"/a","const":1}] | `where` filters arrays
        "from":"/saves","fields":[{"to":"/a","from":"/x"}] | rules[0].fields[0]
        /name {"op":"table","table":"coin"} | "Thieves' Cant" is not in table "coin"
        /purse {"op":"keys","table":"coin"} | key "sp" is not in the table
        /purse {"op":"keys","table":"same"} | two keys map to "x"
        /speed {"op":"keys","table":"coin"} | keys needs an object
        /speed {"op":"case","to":"upper"} | case needs a string
        /name {"op":"scale","factor":2} | scale needs a number
        /name {"op":"to_number"} | is not a number
        /purse {"op":"to_string"} | to_string needs a scalar
        /name {"op":"join","sep":","} | join needs an array
        /name {"op":"each","convert":[]} | each needs an array
    "#;
    for (rule, why) in rows(rules) {
        let refusal = written(rule).unwrap_err();
        assert!(refusal.contains(why), "{rule}: {refusal}");
    }
}

/// Rules run in order over the base, then the drops.
#[test]
fn rules_build_and_drop_places() {
    let built = mapped(
        r#" "base": "copy", "rules": [
            { "to": "/ac/0/value", "const": 12 }, { "to": "/ac/0/type", "const": "armor" },
            { "to": "/ac/-", "const": 7 }, { "to": "/tags", "from": "/tags", "append": true },
            { "to": "/x~1y/~0", "const": true }, { "to": "/purse", "const": { "gp": 1, "sp": 1 } }
        ], "drop": ["/name", "/speed", "/none", "/dice", "/cr", "/empty", "/saves", "/tags/1",
            "/purse/sp", "/nothing/here"] "#,
    );
    let expected = json!({ "ac": [{ "type": "armor", "value": 12 }, 7], "tags": ["a", "a", "b"],
        "x/y": { "~": true }, "purse": { "gp": 1 } });
    assert_eq!(built, Ok(expected));
    let refused = "
        /tags/3 | past the end
        /tags/00 | not an array index
        /speed/x | cannot write below a number
    ";
    for (to, why) in rows(refused) {
        let rules = format!(r#""base":"copy","rules":[{{"to":"{to}","const":0}}]"#);
        let refusal = mapped(&rules).unwrap_err();
        assert!(refusal.contains(why), "{refusal}");
    }
}

/// The identity file changes no person the startup check looks at.
#[test]
fn the_identity_mapping_changes_nobody() {
    let same = SheetMapping::from_json(include_str!("../../mappings/identity.json")).unwrap();
    let people = probes().unwrap();
    assert!(people.len() > 50);
    let unchanged = |npc| same.apply(npc).as_ref() == Ok(npc);
    assert!(people.iter().all(unchanged));
}

#[test]
fn bad_mappings_are_refused_at_startup() {
    let long = "n".repeat(65);
    let files = r#"
        "format":"nope" | format must be "tektomancer-sheet-mapping"
        "version":2 | version 2 is not supported
        "name":"bad name" | name "bad name" must be
        "name":"" | must be 1-64 characters
        "name":"LONG" | must be 1-64 characters
        "rulez":[] | unknown field `rulez`
        "drop":[""] | drop[0]
        "rules":[{"to":"/a","from":"/id","const":1}] | rules[0]: give exactly one of
        "rules":[{"to":"","from":"/id"}] | rules[0].to
        "rules":[{"to":"/a","from":"id"}] | rules[0].from
        "rules":[{"to":"/a","from":"/~2"}] | bad '~' escape
        "rules":[{"to":"/a","template":"{/name"}] | unclosed '{'
        "rules":[{"to":"/a","template":"a}"}] | lone '}'
        "rules":[{"to":"/a","template":"{}"}] | empty placeholder
        "rules":[{"to":"/a","const":1,"fields":[{"to":"/b","const":1}]}] | `fields` needs `from`
        "rules":[{"to":"/a","from":"/id","fields":[]}] | `fields` is empty
        "rules":[{"to":"/a","const":1,"where":{"/x":1}}] | `where` needs `fields`
        "rules":[{"to":"/a","const":1,"optional":true}] | `optional` needs `from`
        "rules":[{"to":"/a","from":"/id","default":1}] | `default` needs `optional: true`
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"shout"}]}] | unknown variant `shout`
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"table","table":"no"}]}] | no table "no"
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"keys","table":"odd"}]}] | not a string
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"split","sep":""}]}] | non-empty `sep`
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"replace","find":"","with":""}]}] | `find`
        "rules":[{"to":"/a","from":"/id","convert":[{"op":"scale","factor":1,"round":13}]}] | 12 decimals
        "rules":[{"to":"/a","from":"/sheet/nope"}] | (probe NPC
    "#;
    for (edit, why) in rows(files) {
        let file = file(&edit.replace("LONG", &long));
        let refusal = SheetMapping::from_json(&file).unwrap_err().to_string();
        assert!(refusal.contains(why), "{edit}: {refusal}");
    }
    let fits = file(r#""name":"NAME""#).replace("NAME", &long[1..]);
    assert!(SheetMapping::from_json(&fits).is_ok());
}
