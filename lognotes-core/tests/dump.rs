//! Dump and sort: a proposed tree becomes ordinary blocks in one undo step, and a refusal writes nothing.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use lognotes_core::ai::{self, DumpProposal, check_source, parse};
use lognotes_core::{
    BlockRow, Config, Error, JsonMode, Marker, ReplaceBlock, Session, SourceError, Store,
};

const SOURCE: &str = "call the dentist, qt bridge leak on resize";

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

fn contents(rows: &[BlockRow]) -> Vec<String> {
    rows.iter().map(|row| row.content.clone()).collect()
}

fn proposal(body: &str) -> DumpProposal {
    DumpProposal::new(
        SOURCE.to_string(),
        parse(body, ai::MAX_NODES).expect("a parsed tree"),
    )
}

fn all(proposal: &DumpProposal) -> Vec<usize> {
    proposal.lines().iter().map(|line| line.index).collect()
}

fn nested() -> DumpProposal {
    proposal(
        r#"{"children":[
            {"text":"call the dentist","marker":"TODO","scheduled":"2026-12-01","children":[]},
            {"text":"qt bridge leak on resize","marker":null,"scheduled":null,"children":[
                {"text":"only on the split view","marker":"DOING","scheduled":null,"children":[]}
            ]}
        ]}"#,
    )
}

#[test]
fn one_block_becomes_a_tree_and_the_source_is_gone() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let source = store.insert_block(day, None, SOURCE).expect("a source");
    let proposal = nested();

    let replaced = store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: SOURCE.to_string(),
            roots: proposal.prune(&all(&proposal)),
        })
        .expect("the tree is written");

    assert_eq!(replaced.block_id, source);
    assert_eq!(replaced.inserted, 3);
    let rows = store.page_blocks(day).expect("blocks");
    assert_eq!(
        contents(&rows),
        vec![
            "call the dentist",
            "qt bridge leak on resize",
            "only on the split view"
        ]
    );
    assert_eq!(
        rows.iter().map(|row| row.depth).collect::<Vec<_>>(),
        vec![0, 0, 1]
    );
    assert_eq!(replaced.first_id, Some(rows[0].id));
    assert_eq!(rows[0].marker, Some(Marker::Todo));
    assert_eq!(rows[0].scheduled_date.as_deref(), Some("2026-12-01"));
    assert_eq!(rows[2].marker, Some(Marker::Doing));
}

#[test]
fn sibling_roots_keep_their_order() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let source = store.insert_block(day, None, SOURCE).expect("a source");
    let proposal = proposal(
        r#"{"children":[
            {"text":"first"},
            {"text":"second"},
            {"text":"third"}
        ]}"#,
    );

    store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: SOURCE.to_string(),
            roots: proposal.prune(&all(&proposal)),
        })
        .expect("the tree is written");

    assert_eq!(
        contents(&store.page_blocks(day).expect("blocks")),
        vec!["first", "second", "third"]
    );
}

#[test]
fn one_undo_restores_the_source_byte_for_byte() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let text = "  keep my spaces\r\nand the line break  ";
    let source = store.insert_block(day, None, text).expect("a source");
    store
        .set_marker(source, Some(Marker::Doing))
        .expect("marker");
    store
        .set_scheduled(source, Some("2026-12-04"))
        .expect("date");

    let proposal = nested();
    store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: text.to_string(),
            roots: proposal.prune(&all(&proposal)),
        })
        .expect("the tree is written");
    assert_eq!(store.page_blocks(day).expect("blocks").len(), 3);

    assert!(store.undo().expect("undo"), "one press is the whole revert");
    let rows = store.page_blocks(day).expect("blocks");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, source);
    assert_eq!(rows[0].content, text);
    assert_eq!(rows[0].marker, Some(Marker::Doing));
    assert_eq!(rows[0].scheduled_date.as_deref(), Some("2026-12-04"));

    assert!(
        store.redo().expect("redo"),
        "the same action puts the tree back"
    );
    assert_eq!(
        contents(&store.page_blocks(day).expect("blocks")),
        vec![
            "call the dentist",
            "qt bridge leak on resize",
            "only on the split view"
        ]
    );
}

#[test]
fn a_source_that_changed_is_refused_and_writes_nothing() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let source = store.insert_block(day, None, SOURCE).expect("a source");
    store
        .update_content(source, "edited under the sheet")
        .expect("edit");

    let proposal = nested();
    let error = store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: SOURCE.to_string(),
            roots: proposal.prune(&all(&proposal)),
        })
        .expect_err("the base text no longer matches");

    match error {
        Error::BlockChanged { current } => assert_eq!(current, "edited under the sheet"),
        other => panic!("a changed block was reported as {other:?}"),
    }
    let rows = store.page_blocks(day).expect("blocks");
    assert_eq!(contents(&rows), vec!["edited under the sheet"]);

    assert!(store.undo().expect("undo"), "the refusal left no undo step");
    assert_eq!(
        contents(&store.page_blocks(day).expect("blocks")),
        vec![SOURCE]
    );
}

#[test]
fn a_source_with_children_is_refused() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let source = store.insert_block(day, None, SOURCE).expect("a source");
    let child = store
        .insert_block(day, Some(source), "child")
        .expect("a child");
    store.indent(child).expect("nest the child");

    let proposal = nested();
    let error = store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: SOURCE.to_string(),
            roots: proposal.prune(&all(&proposal)),
        })
        .expect_err("children are not replaced silently");

    assert!(matches!(error, Error::HasChildren(1)));
    assert_eq!(
        contents(&store.page_blocks(day).expect("blocks")),
        vec![SOURCE, "child"]
    );
}

#[test]
fn an_empty_tree_is_refused() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-11-29").expect("a day");
    let source = store.insert_block(day, None, SOURCE).expect("a source");
    let proposal = nested();

    assert!(proposal.prune(&[]).is_empty(), "nothing accepted, no tree");
    let error = store
        .replace_block_with_tree(&ReplaceBlock {
            block_id: source,
            base_content: SOURCE.to_string(),
            roots: Vec::new(),
        })
        .expect_err("an empty tree has nothing to write");

    assert!(matches!(error, Error::BadTree(_)));
    assert_eq!(
        contents(&store.page_blocks(day).expect("blocks")),
        vec![SOURCE]
    );
}

#[test]
fn an_invalid_scheduled_date_is_dropped_by_parse() {
    let parsed = parse(
        r#"{"children":[
            {"text":"impossible","scheduled":"2026-02-30"},
            {"text":"vague","scheduled":"next friday"},
            {"text":"real","scheduled":"2026-12-01"}
        ]}"#,
        ai::MAX_NODES,
    )
    .expect("a parsed tree");

    assert_eq!(parsed.roots[0].scheduled_date, None);
    assert_eq!(parsed.roots[1].scheduled_date, None);
    assert_eq!(
        parsed.roots[2].scheduled_date.as_deref(),
        Some("2026-12-01")
    );
}

#[test]
fn the_node_cap_cuts_the_tail_and_reports_it() {
    let parsed = parse(
        r#"{"children":[
            {"text":"one"},{"text":"two"},{"text":"three"},{"text":"four"},{"text":"five"}
        ]}"#,
        3,
    )
    .expect("a parsed tree");

    assert_eq!(parsed.roots.len(), 3);
    assert!(parsed.truncated);
    assert_eq!(parsed.dropped, 0);
}

#[test]
fn unchecking_a_parent_takes_its_subtree() {
    let proposal = nested();
    let lines = proposal.lines();
    assert_eq!(lines.len(), 3);

    let only_child = proposal.prune(&[2]);
    assert!(only_child.is_empty(), "the child's parent was unchecked");

    let only_siblings = proposal.prune(&[0, 1]);
    assert_eq!(only_siblings.len(), 2);
    assert_eq!(only_siblings[1].text, "qt bridge leak on resize");
    assert!(
        only_siblings[1].children.is_empty(),
        "the unchecked child stays out"
    );
}

#[test]
fn lines_and_prune_share_one_pre_order_index() {
    let proposal = nested();
    let lines = proposal.lines();

    assert_eq!(lines[0].index, 0);
    assert_eq!(lines.last().expect("lines").index, lines.len() - 1);
    assert_eq!(
        proposal.prune(&[0])[0].text,
        lines[0].node.text,
        "index zero is the first root on both sides"
    );

    let kept = proposal.prune(&all(&proposal));
    let kept_texts: Vec<&str> = {
        let mut texts = Vec::new();
        collect_texts(&kept, &mut texts);
        texts
    };
    let line_texts: Vec<&str> = lines.iter().map(|line| line.node.text.as_str()).collect();
    assert_eq!(kept_texts, line_texts);
}

fn collect_texts<'a>(nodes: &'a [lognotes_core::NewBlock], out: &mut Vec<&'a str>) {
    for node in nodes {
        out.push(node.text.as_str());
        collect_texts(&node.children, out);
    }
}

#[test]
fn a_source_must_fit_in_one_call() {
    assert!(matches!(check_source("  \n\t"), Err(SourceError::Empty)));

    let long = "x".repeat(ai::MAX_SOURCE_BYTES + 1);
    match check_source(&long) {
        Err(SourceError::TooLarge { bytes, max }) => {
            assert_eq!(bytes, long.len());
            assert_eq!(max, ai::MAX_SOURCE_BYTES);
        }
        other => panic!("an over-long source was reported as {other:?}"),
    }
}

#[test]
fn parse_accepts_the_shapes_the_prompt_allows() {
    let bare = parse(r#"[{"text":"one"},{"text":"two"}]"#, ai::MAX_NODES).expect("an array");
    assert_eq!(bare.roots.len(), 2);

    let fenced = parse(
        "```json\n{\"nodes\":[{\"text\":\"one\"}]}\n```",
        ai::MAX_NODES,
    )
    .expect("a fenced reply");
    assert_eq!(fenced.roots[0].text, "one");

    let spliced = parse(
        r#"{"children":[{"text":"  ","children":[{"text":"child"}]}]}"#,
        ai::MAX_NODES,
    )
    .expect("an empty parent");
    assert_eq!(spliced.roots.len(), 1);
    assert_eq!(spliced.roots[0].text, "child");

    let dropped = parse(
        r#"{"children":[{"text":""},{"text":"kept"},{"text":"   "}]}"#,
        ai::MAX_NODES,
    )
    .expect("empty leaves are dropped");
    assert_eq!(dropped.dropped, 2);
    assert_eq!(dropped.roots.len(), 1);
}

fn config(port: u16) -> Config {
    Config {
        base_url: format!("http://127.0.0.1:{port}"),
        endpoint: "/chat/completions".to_string(),
        model: "local-model".to_string(),
        headers: vec![("Authorization".to_string(), "Bearer s3cret".to_string())],
        session: Some(Session {
            header: "x-opencode-session".to_string(),
            id: "sess-42".to_string(),
        }),
        timeout: Duration::from_secs(10),
        json: JsonMode {
            field: Some("response_format".to_string()),
            value: serde_json::json!({"type": "json_object"}),
            retry_without: true,
        },
        params: serde_json::json!({}),
        prompt: None,
        max_nodes: ai::MAX_NODES,
        max_pages: 300,
    }
}

#[test]
fn the_client_speaks_to_a_local_endpoint() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("the address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(10));
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a read timeout");
        let request = read_request(&mut stream);

        let content = r#"{"children":[{"text":"call the dentist","marker":"TODO"}]}"#;
        let body = serde_json::json!({"choices": [{"message": {"content": content}}]}).to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("the reply");
        stream.flush().expect("flush");
        request
    });

    let dump = ai::interpret(
        &config(port),
        "call the dentist",
        &["Dentist".to_string()],
        "2026-11-29",
    )
    .expect("a reply");
    let request = server.join().expect("the stub thread");

    assert_eq!(dump.roots.len(), 1);
    assert_eq!(dump.roots[0].text, "call the dentist");
    assert_eq!(dump.roots[0].marker, Some(Marker::Todo));

    let (head, body) = request.split_once("\r\n\r\n").expect("a body");
    let mut lines = head.lines();
    assert_eq!(lines.next(), Some("POST /chat/completions HTTP/1.1"));

    let headers: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(": ")).collect();
    let header = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| *value)
    };
    assert_eq!(header("authorization"), Some("Bearer s3cret"));
    assert_eq!(header("x-opencode-session"), Some("sess-42"));
    assert_eq!(
        header("user-agent"),
        Some(concat!("lognotes/", env!("CARGO_PKG_VERSION")))
    );
    assert_eq!(header("content-type"), Some("application/json"));

    let body: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(body["model"], "local-model");
    assert_eq!(body["messages"][1]["content"], "call the dentist");
    let system = body["messages"][0]["content"]
        .as_str()
        .expect("a system message");
    assert!(system.contains("Today is 2026-11-29."));
    assert!(system.contains("Known pages: Dentist."));
}

#[test]
fn an_empty_tree_is_reported_as_nothing_to_keep() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("the address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = accept(&listener, Duration::from_secs(10));
        read_request(&mut stream);
        let body = serde_json::json!({
            "choices": [{"message": {"content": "{\"children\":[]}"}}]
        })
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("the reply");
        stream.flush().expect("flush");
    });

    let error =
        ai::interpret(&config(port), "a thought", &[], "2026-11-29").expect_err("nothing to keep");
    server.join().expect("the stub thread");
    assert!(matches!(error, ai::FetchError::NothingToKeep));
}

fn accept(listener: &TcpListener, limit: Duration) -> (TcpStream, SocketAddr) {
    listener.set_nonblocking(true).expect("nonblocking accept");
    let deadline = Instant::now() + limit;
    loop {
        match listener.accept() {
            Ok((stream, address)) => {
                // Windows inherits the listener's non-blocking mode; the reader expects a blocking
                // stream, as Linux gives it.
                stream.set_nonblocking(false).expect("a blocking stream");
                return (stream, address);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "the client never connected");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("could not accept: {error}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let body_start = loop {
        let read = stream.read(&mut chunk).expect("the request headers");
        assert!(read > 0, "the client closed before the headers ended");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = find(&buffer, b"\r\n\r\n") {
            break position + 4;
        }
    };

    let head = String::from_utf8_lossy(&buffer[..body_start]).to_string();
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);

    while buffer.len() < body_start + length {
        let read = stream.read(&mut chunk).expect("the request body");
        assert!(read > 0, "the client closed before the body ended");
        buffer.extend_from_slice(&chunk[..read]);
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
