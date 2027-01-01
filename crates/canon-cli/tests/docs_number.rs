//! Integration tests for `canon docs number`.

#[path = "support/hermetic.rs"]
mod hermetic;

use serde_json::Value;
use tempfile::TempDir;

fn run_json(args: &[&str]) -> (i32, Value) {
    let out = hermetic::canon().args(args).output().expect("spawn canon");
    let code = out.status.code().unwrap_or(-1);
    let body: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "expected JSON from {args:?} (exit {code}): {e}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, body)
}

#[test]
fn docs_number_dry_run_previews_and_write_passes_docs_check() {
    let dir = TempDir::new().unwrap();
    let doc = dir.path().join("01-checkout.md");
    let original = "\
---
schema: design-doc/1
doc_id: acme-01-checkout
kind: design-doc
entity: checkout
owner: checkout-owner
---

## 범위 {#scope}

결제 범위를 정한다.

## 용어 {#terms}

- 장바구니: 결제 전 품목 묶음.

## 결제 {#checkout}

- 정상: 결제를 완료한다 `[가정]`.
- 이탈: 취소를 처리한다 `[가정]`.
- 실패: 거절 사유를 보인다.
- 시간 경과: 만료된 장바구니를 닫는다.

## 환불 {#refund}

- 정상: 환불을 접수한다 `[가정]`.
- 이탈: 환불 신청을 취소한다.
- 실패: 환불 실패를 알린다.
- 시간 경과: 7일이 지나면 만료된다 `[미결]`.
";
    std::fs::write(&doc, original).unwrap();
    let questions = dir.path().join("open.json");
    std::fs::write(
        &questions,
        r#"[{"file":"01-checkout.md","line":29,"kind":"open","question":"환불 만료 기간을 7일로 둘 것인가?","reason":"법무 확인 대기"}]"#,
    )
    .unwrap();

    let doc_str = doc.to_str().unwrap();
    let q_str = questions.to_str().unwrap();

    // 1. `--dry-run` reports exact counts without modifying the file.
    let (code, body) = run_json(&[
        "docs",
        "number",
        doc_str,
        "--due",
        "2027-01-20",
        "--questions",
        q_str,
        "--dry-run",
        "--json",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["ok"], true, "{body}");
    assert_eq!(body["data"]["dryRun"], true, "{body}");
    assert_eq!(body["data"]["filesChanged"], 1, "{body}");
    assert_eq!(body["data"]["assumptionsNumbered"], 3, "{body}");
    assert_eq!(body["data"]["assumptionIdsCreated"], 2, "{body}");
    assert_eq!(body["data"]["openQuestionsNumbered"], 1, "{body}");
    assert_eq!(body["data"]["openQuestionIdsCreated"], 1, "{body}");
    assert_eq!(body["data"]["tableRowsAdded"], 3, "{body}");
    assert_eq!(
        std::fs::read_to_string(&doc).unwrap(),
        original,
        "dry-run must not modify file"
    );

    // 2. Real run writes file and creates `{#open-questions}`.
    let (code, body) = run_json(&[
        "docs",
        "number",
        doc_str,
        "--due",
        "2027-01-20",
        "--questions",
        q_str,
        "--json",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["dryRun"], false, "{body}");
    assert_eq!(body["data"]["filesChanged"], 1, "{body}");
    let after_first = std::fs::read_to_string(&doc).unwrap();
    assert!(after_first.contains("결제를 완료한다 `[가정]` TBR-01."));
    assert!(after_first.contains("취소를 처리한다 `[가정]` TBR-01."));
    assert!(after_first.contains("환불을 접수한다 `[가정]` TBR-02."));
    assert!(after_first.contains("7일이 지나면 만료된다 `[미결]` TBR-03."));
    assert!(after_first.contains("## 열린 점 {#open-questions}"));
    assert!(after_first.contains("| TBR-03 | 환불 만료 기간을 7일로 둘 것인가? | 법무 확인 대기 | checkout-owner | 2027-01-20 |"));

    // 3. Second run is strictly idempotent (zero changes, byte-identical).
    let (code, body) = run_json(&[
        "docs",
        "number",
        doc_str,
        "--due",
        "2027-01-20",
        "--questions",
        q_str,
        "--json",
    ]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["filesChanged"], 0, "{body}");
    assert_eq!(std::fs::read_to_string(&doc).unwrap(), after_first);

    // 4. `canon docs check` passes with zero errors on the numbered document!
    let (code, body) = run_json(&["docs", "check", doc_str, "--json"]);
    assert_eq!(code, 0, "{body}");
    assert_eq!(body["data"]["clean"], true, "{body}");
    assert_eq!(body["data"]["errors"], 0, "{body}");
}

#[test]
fn docs_number_refuses_missing_open_question_without_writing_any_file() {
    let dir = TempDir::new().unwrap();
    let doc_a = dir.path().join("a.md");
    let doc_b = dir.path().join("b.md");
    let raw_a = "## A {#a}\n\n가정 문장 `[가정]`.\n";
    let raw_b = "## B {#b}\n\n미결 문장 `[미결]`.\n";
    std::fs::write(&doc_a, raw_a).unwrap();
    std::fs::write(&doc_b, raw_b).unwrap();

    let (code, body) = run_json(&[
        "docs",
        "number",
        doc_a.to_str().unwrap(),
        doc_b.to_str().unwrap(),
        "--owner",
        "team",
        "--due",
        "2027-01-20",
        "--json",
    ]);
    assert_eq!(code, 2, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["error"]["code"], "INPUT_INVALID", "{body}");
    assert_eq!(body["error"]["refused"], true, "{body}");
    assert_eq!(
        std::fs::read_to_string(&doc_a).unwrap(),
        raw_a,
        "must not partially modify earlier files when another file is refused"
    );
    assert_eq!(std::fs::read_to_string(&doc_b).unwrap(), raw_b);
}
