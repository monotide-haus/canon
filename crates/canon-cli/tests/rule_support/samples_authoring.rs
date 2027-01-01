//! Values the sweeps give an argument of this group's commands when neither the example nor its value name does:
//! `(command, argument, value)`.

pub const SAMPLES: &[(&str, &str, &str)] = &[
    ("works open", "answer", "join:5ad569a6"),
    ("items replace", "changed", "design#sign-in"),
    ("items replace", "split", "design#code"),
    ("items replace", "instead", "design#sign-in"),
    ("items replace", "decision", "#412"),
    ("items mark", "decision", "#412"),
    ("directives mark", "decision", "#412"),
    ("directives mark", "evidence", "acme/app#42"),
    ("directives mark", "enforced-by", "lint:no-unwrap"),
    ("directives mark", "work", "w1"),
    ("directives mark", "work-repo", "acme/app"),
    ("directives mark", "into", "design#login"),
    (
        "directives mark",
        "rev",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ),
    ("directives mark", "tag", "v1.2.0"),
    ("directives mark", "pr", "42"),
    ("directives mark", "release-repo", "acme/shop"),
    ("docs check", "changed-since", "HEAD"),
    ("docs check", "approval-ref", "approve-1"),
];
