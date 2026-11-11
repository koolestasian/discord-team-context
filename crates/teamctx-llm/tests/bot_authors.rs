//! `llm.include_bot_authors` (ADR 0015): bot and webhook authors are excluded from model
//! context unless their external id is listed. Everything here is fictional; the bridge
//! and relay stand for a proxy and a chat bridge that carry people's messages.

#![expect(clippy::unwrap_used, reason = "test setup must fail loudly")]

use std::collections::{BTreeSet, HashSet};

use teamctx_core::citation::CitationId;
use teamctx_core::id::{MemberId, MessageId, Snowflake, SourceId};
use teamctx_core::record::{CreatedVia, EntryKind, EntryTitle, NewEntry, ShortId};
use teamctx_core::repo::{DirectoryRead, IngestWrite, MessageRead, RecordWrite};
use teamctx_core::source::{
    Channel, ChannelKind, Member, Message, MessageRef, SourceEvent, SourceKind,
};
use teamctx_core::time::UnixMillis;
use teamctx_llm::{
    Answer, AskConfig, AskPipeline, AskRequest, Asker, Bundle, BundleLimits, FakeProvider,
    InMemoryLedger, Items, Scope,
};
use teamctx_store::Store;

const NOW: i64 = 1_777_000_000_000;
const MINUTE: i64 = 60_000;

/// A proxy that posts a person's words under their name (a bot account).
const BRIDGE: u64 = 201;
/// A chat bridge that posts through a webhook (the author is the webhook id).
const RELAY: u64 = 202;
/// An automated digest bot: the kind that must stay excluded.
const DIGEST: u64 = 203;

fn sf(raw: u64) -> Snowflake {
    Snowflake::new(raw).unwrap()
}

fn at(millis: i64) -> UnixMillis {
    UnixMillis::from_millis(millis)
}

struct Fixture {
    store: Store,
    source: SourceId,
    ines: MemberId,
}

impl Fixture {
    fn message(&self, id: u64) -> MessageId {
        self.store
            .message_by_ref(
                self.source,
                MessageRef {
                    channel: sf(301),
                    message: sf(id),
                },
            )
            .unwrap()
            .unwrap()
            .id
    }

    fn cite(&self, id: u64) -> CitationId {
        CitationId::Message(self.message(id))
    }

    fn entry(&mut self, title: &str, copied_from: u64) -> ShortId {
        let title = EntryTitle::copy_from_message(title).unwrap();
        let created = self
            .store
            .create_entry(&NewEntry {
                kind: EntryKind::Decision,
                title,
                title_is_copied: true,
                owner: Some(self.ines),
                due_at: None,
                source_message: Some(self.message(copied_from)),
                created_by: self.ines,
                created_via: CreatedVia::Slash,
                tags: Vec::new(),
                replaces: None,
                created_at: at(NOW - 500 * MINUTE),
            })
            .unwrap();
        created.short_id()
    }
}

// Message ids: 1 human, 2 bridge, 3 relay, 4 digest.
fn setup() -> Fixture {
    let mut store = Store::in_memory().unwrap();
    let source = store
        .upsert_source(SourceKind::Discord, sf(1), "Quillmoor (fictional)")
        .unwrap();
    let person = |id, name: &str, is_bot| Member {
        id: sf(id),
        display_name: name.to_owned(),
        is_bot,
    };
    let ines = person(101, "Ines Varrow", false);
    let bridge = person(BRIDGE, "Mira via bridge", true);
    let relay = person(RELAY, "Tobias via relay", true);
    let digest = person(DIGEST, "kilnwatch", true);
    let message = |id: u64, author: &Member, text: &str| Message {
        id: MessageRef {
            channel: sf(301),
            message: sf(id),
        },
        author: Some(author.clone()),
        content: text.to_owned(),
        mentions: Vec::new(),
        reply_to: None,
        attachment_names: Vec::new(),
        created_at: at(NOW - 100 * MINUTE + i64::try_from(id).unwrap() * 10 * MINUTE),
        edited_at: None,
    };
    let events = [
        SourceEvent::ChannelUpsert(Channel {
            id: sf(301),
            parent: None,
            kind: ChannelKind::Text,
            name: "general".to_owned(),
            topic: None,
            included: true,
            archived: false,
        }),
        SourceEvent::MemberUpsert(ines.clone()),
        SourceEvent::MemberUpsert(bridge.clone()),
        SourceEvent::MemberUpsert(relay.clone()),
        SourceEvent::MemberUpsert(digest.clone()),
        SourceEvent::MessageUpsert(message(1, &ines, "kiln firing moves to thursday")),
        SourceEvent::MessageUpsert(message(2, &bridge, "kiln glaze test passed on the bridge")),
        SourceEvent::MessageUpsert(message(3, &relay, "kiln door seal replaced via the relay")),
        SourceEvent::MessageUpsert(message(4, &digest, "kiln weekly digest: nothing to report")),
    ];
    for event in &events {
        store.apply_event(source, event, at(NOW)).unwrap();
    }
    let ines = store
        .member_by_external(source, sf(101))
        .unwrap()
        .unwrap()
        .id;
    Fixture {
        store,
        source,
        ines,
    }
}

fn allow(ids: &[u64]) -> BundleLimits {
    BundleLimits {
        include_bot_authors: ids.iter().copied().map(sf).collect::<BTreeSet<_>>(),
        ..BundleLimits::default()
    }
}

fn retrieve(fx: &Fixture, limits: &BundleLimits) -> Bundle {
    Bundle::retrieve(&fx.store, "kiln", at(NOW), limits).unwrap()
}

#[test]
fn bots_are_excluded_by_default() {
    let fx = setup();
    let ids = retrieve(&fx, &BundleLimits::default()).ids();
    assert!(ids.contains(&fx.cite(1)));
    for bot in [2, 3, 4] {
        assert!(!ids.contains(&fx.cite(bot)), "bot message {bot}");
    }
}

#[test]
fn a_listed_bot_is_included_and_rendered_like_a_person() {
    let fx = setup();
    let bundle = retrieve(&fx, &allow(&[BRIDGE]));
    let ids = bundle.ids();
    assert!(ids.contains(&fx.cite(2)));
    assert!(!ids.contains(&fx.cite(3)));
    assert!(!ids.contains(&fx.cite(4)));

    let line_of = |n: u64| {
        bundle
            .sources()
            .iter()
            .find(|s| s.id() == fx.cite(n))
            .unwrap()
            .text()
            .to_owned()
    };
    let bridge_line = line_of(2);
    let person_line = line_of(1);
    assert!(
        bridge_line.starts_with(&format!(
            "{} #general Mira via bridge 2026-",
            fx.cite(2).marker()
        )),
        "{bridge_line}"
    );
    assert!(bridge_line.ends_with(": kiln glaze test passed on the bridge"));
    assert!(person_line.starts_with(&format!(
        "{} #general Ines Varrow 2026-",
        fx.cite(1).marker()
    )));
    assert!(
        bundle
            .sources()
            .iter()
            .find(|s| s.id() == fx.cite(2))
            .unwrap()
            .link()
            .is_some()
    );
}

#[test]
fn a_listed_webhook_author_is_included() {
    let fx = setup();
    let ids = retrieve(&fx, &allow(&[RELAY])).ids();
    assert!(ids.contains(&fx.cite(3)));
    assert!(!ids.contains(&fx.cite(2)));
    assert!(!ids.contains(&fx.cite(4)));
}

#[test]
fn an_unlisted_bot_stays_excluded_when_another_is_listed() {
    let fx = setup();
    let ids = retrieve(&fx, &allow(&[BRIDGE, RELAY])).ids();
    assert!(ids.contains(&fx.cite(2)));
    assert!(ids.contains(&fx.cite(3)));
    assert!(!ids.contains(&fx.cite(4)), "the digest bot is not listed");
}

#[test]
fn a_copied_title_follows_its_source_authors_listing() {
    let mut fx = setup();
    let from_bridge = fx.entry("kiln glaze test passed on the bridge", 2);
    let from_digest = fx.entry("kiln weekly digest: nothing to report", 4);

    let none = retrieve(&fx, &BundleLimits::default()).ids();
    assert!(!none.contains(&CitationId::Entry(from_bridge)));
    assert!(!none.contains(&CitationId::Entry(from_digest)));

    let listed = retrieve(&fx, &allow(&[BRIDGE])).ids();
    assert!(listed.contains(&CitationId::Entry(from_bridge)));
    assert!(!listed.contains(&CitationId::Entry(from_digest)));
}

#[test]
fn summaries_follow_the_same_rule() {
    let mut fx = setup();
    let from_bridge = fx.entry("kiln glaze test passed on the bridge", 2);
    let from_digest = fx.entry("kiln weekly digest: nothing to report", 4);
    let items = Items {
        entries: vec![from_bridge, from_digest],
        messages: vec![fx.message(1), fx.message(2), fx.message(3), fx.message(4)],
    };

    let default = Bundle::of_items(&fx.store, &items, &BundleLimits::default(), Scope::All)
        .unwrap()
        .ids();
    assert_eq!(default, HashSet::from([fx.cite(1)]));

    let listed = Bundle::of_items(&fx.store, &items, &allow(&[BRIDGE]), Scope::All)
        .unwrap()
        .ids();
    let expected: HashSet<CitationId> = [fx.cite(1), fx.cite(2), CitationId::Entry(from_bridge)]
        .into_iter()
        .collect();
    assert_eq!(listed, expected);
}

#[tokio::test]
async fn the_provider_request_carries_listed_bots_only() {
    let fx = setup();
    let config = AskConfig {
        bundle: allow(&[BRIDGE]),
        ..AskConfig::default()
    };
    let pipe = AskPipeline::new(FakeProvider::fixed("NOT_FOUND"), config);
    let ledger = InMemoryLedger::new();
    let request = AskRequest {
        asker: Asker::Member(MemberId::new(1).unwrap()),
        question: "kiln",
        now: at(NOW),
    };
    let prepared = pipe.prepare(&fx.store, &ledger, &request).unwrap();
    let result = pipe.run(&ledger, prepared).await.unwrap();
    assert!(matches!(result.answer, Answer::NotFound(_)));

    let sent: String = pipe
        .provider()
        .requests()
        .iter()
        .map(|r| r.user.clone())
        .collect();
    assert!(sent.contains("kiln glaze test passed on the bridge"));
    assert!(sent.contains("kiln firing moves to thursday"));
    assert!(!sent.contains("kiln door seal replaced via the relay"));
    assert!(!sent.contains("kiln weekly digest"));
}
