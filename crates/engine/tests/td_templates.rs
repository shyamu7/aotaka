#[path = "../kasugai.rs"]
mod kasugai;
use serde_json::{Value, json};

fn raw(items: Value) -> Value {
    json!([{"name":"ホットケーキ積み","forms":[{"section":"test","existing":[],"items":items}]}])
}
fn collect(v: &Value) -> Vec<Value> {
    let mut rows = Vec::new();
    kasugai::import(&serde_json::to_vec(v).unwrap(), |b, n, p, c, pc, _| {
        rows.push(json!([b, n, p, c, pc]))
    })
    .unwrap();
    rows
}

#[test]
fn ordered_last_and_duplicates() {
    let mut v = raw(json!([
 {"piece":"T","cells":[[0,0],[1,0],[2,0],[1,1]],"last":true},
 {"piece":"I","cells":[[6,0],[7,0],[8,0],[9,0]],"last":false}]));
    let original = v[0]["forms"][0].clone();
    v[0]["forms"].as_array_mut().unwrap().push(original);
    let r = collect(&v);
    assert_eq!(r.len(), 2);
    assert_eq!(r[0][2], "I");
    assert_eq!(r[1][2], "T");
    assert_eq!(r[1][0], json!([0, 0, 0, 0, 0, 0, 1, 1, 1, 1]));
}
#[test]
fn gap_then_clear() {
    let mut v = raw(json!([
 {"piece":"O","cells":[[0,1],[1,1],[0,2],[1,2]],"gap_rows":[0],"last":false},
 {"piece":"I","cells":[[6,0],[7,0],[8,0],[9,0]],"last":false}]));
    v[0]["forms"][0]["existing"] = json!([[0, 0], [1, 0], [2, 0], [3, 0], [4, 0], [5, 0]]);
    let r = collect(&v);
    assert_eq!(r.len(), 2);
    assert_eq!(r[0][2], "O");
    assert_eq!(r[0][3], json!([[0, 0], [0, 1], [1, 0], [1, 1]]));
    assert_eq!(r[1][4], true);
}
#[test]
fn rejects_no_partial() {
    let valid = raw(json!([{"piece":"I","cells":[[6,0],[7,0],[8,0],[9,0]],"last":false}]));
    for (k, value) in [
        ("cells", json!([[0, 0], [0, 1], [0, 1], [0, 2]])),
        ("cells", json!([[0, 24], [1, 24], [2, 24], [3, 24]])),
        ("cells", json!([[0, 2], [1, 2], [2, 2], [3, 2]])),
        ("piece", json!("K")),
        ("piece", json!("T")),
        ("gap_rows", json!([99])),
    ] {
        let mut second = valid[0].clone();
        second["name"] = json!("皐月積み");
        second["forms"][0]["items"][0][k] = value;
        let data = serde_json::to_vec(&json!([valid[0], second])).unwrap();
        assert!(kasugai::import(&data, |_, _, _, _, _, _| panic!("partial output")).is_err());
    }
    assert!(kasugai::import(&vec![0; 1_048_577], |_, _, _, _, _, _| unreachable!()).is_err());
}

#[test]
fn shared_geometry_keeps_distinct_forms_and_completion() {
    let mut input = raw(json!([{"piece":"I","cells":[[6,0],[7,0],[8,0],[9,0]],"last":false}]));
    let mut other = input[0]["forms"][0].clone();
    other["section"] = json!("test 2");
    other["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"piece":"O","cells":[[0,0],[1,0],[0,1],[1,1]],"last":true}));
    input[0]["forms"].as_array_mut().unwrap().push(other);
    let mut shared = None;
    let sections = kasugai::import(
        &serde_json::to_vec(&input).unwrap(),
        |_, _, piece, _, _, forms| {
            if piece == "I" {
                shared = Some(forms);
            }
        },
    )
    .unwrap();
    assert_eq!(sections[1].1, "test 2");
    assert_eq!(
        shared.unwrap().into_iter().collect::<Vec<_>>(),
        [(0, true), (1, false)]
    );
}
