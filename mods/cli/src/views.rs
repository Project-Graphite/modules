use serde_json::Value;

const VIEW: &str = "title note empty problem rows buttons now again about earlier";
const ROW: &str = "id of head note title sub value icon tone bar mark open press buttons text as from \
                   here at about numbers bars write choose chosen most keep";
const WRITE: &str = "hint lines send press";
const CHOOSE: &str = "id many from own";
const BUTTON: &str = "title icon press open strong danger hold confirm guarded write";
const NOTICE: &str = "id mod title text icon open buttons until quiet about away at";

fn look(value: &Value, at: &str, known: &str, into: &mut Vec<String>) {
    let Value::Object(fields) = value else {
        into.push(format!("{at} has to be an object, in {{ }}"));
        return;
    };
    for name in fields.keys() {
        if !known.split_whitespace().any(|one| one == name) {
            into.push(format!("{at}.{name} is not a field of the standard"));
        }
    }
}

fn each(
    value: &Value,
    at: &str,
    into: &mut Vec<String>,
    does: impl Fn(&Value, &str, &mut Vec<String>),
) {
    match value {
        Value::Null => {}
        Value::Array(items) => {
            for (number, item) in items.iter().enumerate() {
                does(item, &format!("{at}[{number}]"), into);
            }
        }
        _ => into.push(format!("{at} has to be a list, in [ ]")),
    }
}

fn button(value: &Value, at: &str, into: &mut Vec<String>) {
    look(value, at, BUTTON, into);
}

fn row(value: &Value, at: &str, into: &mut Vec<String>) {
    look(value, at, ROW, into);
    if value
        .get("here")
        .is_some_and(|here| *here != Value::Bool(true) && !here.is_string())
    {
        into.push(format!("{at}.here has to be true or the id of another row"));
    }
    each(&value["buttons"], &format!("{at}.buttons"), into, button);
    for (name, known) in [("write", WRITE), ("choose", CHOOSE)] {
        if let Some(part) = value.get(name) {
            look(part, &format!("{at}.{name}"), known, into);
        }
    }
}

pub fn view(value: &Value) -> Vec<String> {
    let mut remarks = Vec::new();
    look(value, "view", VIEW, &mut remarks);
    each(&value["rows"], "view.rows", &mut remarks, row);
    each(&value["buttons"], "view.buttons", &mut remarks, button);
    remarks
}

pub fn notice(value: &Value) -> Vec<String> {
    let mut remarks = Vec::new();
    look(value, "notice", NOTICE, &mut remarks);
    each(&value["buttons"], "notice.buttons", &mut remarks, button);
    remarks
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_field_nobody_draws_is_named_and_the_others_are_not() {
        let right = json!({
            "title": "Dice", "earlier": 3,
            "rows": [
                {"id": "a", "title": "Four", "at": 5, "here": true, "open": 1, "of": {"kind": "d6"}},
                {"text": "Hi", "from": "person"},
                {"write": {"hint": "Say", "send": "Send", "press": 1}, "most": 10, "keep": true, "about": "a"},
                {"choose": {"id": "c", "from": []}, "chosen": ["x"]},
            ],
            "buttons": [{"title": "Throw", "press": 1, "guarded": true}],
        });
        assert_eq!(view(&right), Vec::<String>::new());
        let wrong = json!({"colour": 1, "rows": [{"titel": "x", "here": false, "buttons": [{"click": 1}]}, 5], "buttons": {}});
        assert_eq!(
            view(&wrong),
            [
                "view.colour is not a field of the standard",
                "view.rows[0].titel is not a field of the standard",
                "view.rows[0].here has to be true or the id of another row",
                "view.rows[0].buttons[0].click is not a field of the standard",
                "view.rows[1] has to be an object, in { }",
                "view.buttons has to be a list, in [ ]",
            ]
        );
        assert_eq!(
            notice(&json!({"id": "a", "title": "x", "away": true, "loud": 1})).len(),
            1
        );
    }
}
