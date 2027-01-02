use cua_spacesd_client::pb;

use crate::support::Harness;

#[tokio::test]
async fn a_view_only_page_while_an_agent_owns_and_full_access_for_a_person() {
    let h = Harness::start().await;
    let agent_page = h.open_page_for().await;
    assert!(agent_page.view_only);
    assert!(agent_page.clipboard_off);
    assert_eq!(
        agent_page.fragment,
        format!(
            "ticket={}&view_only=1&clipboard=0&audio=off",
            agent_page.key
        )
    );
    let tickets = h.state().viewer_ticket_requests();
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].policy, pb::SessionPolicy::ViewOnly as i32);
    assert_eq!(tickets[0].ttl_seconds, 12 * 60 * 60);
    assert!(!tickets[0].clipboard);
    assert!(tickets[0].files_root.is_empty());
    assert!(!tickets[0].audio_uplink);
    assert_eq!(tickets[0].principal_id, None);
    let media = h.open_media(&agent_page, pb::SessionPolicy::ViewOnly).await;
    assert_eq!(media.policy, pb::SessionPolicy::ViewOnly as i32);
    assert_eq!(media.codecs, vec![pb::MediaCodec::H264 as i32]);

    let _epoch = h.take(h.id).await;
    let person_page = h.open_page_for().await;
    assert!(!person_page.view_only);
    assert!(person_page.clipboard_off);
    assert_eq!(
        person_page.fragment,
        format!("ticket={}&clipboard=0&audio=off", person_page.key)
    );
    let tickets = h.state().viewer_ticket_requests();
    assert_eq!(tickets.len(), 2);
    assert_eq!(tickets[1].policy, pb::SessionPolicy::AllowActivation as i32);
    assert_eq!(tickets[1].ttl_seconds, 12 * 60 * 60);
    assert_eq!(tickets[1].principal_id.as_deref(), Some("pasokon-person"));
    let media = h
        .open_media(&person_page, pb::SessionPolicy::AllowActivation)
        .await;
    assert_eq!(media.policy, pb::SessionPolicy::AllowActivation as i32);
    assert!(h.state().viewer_ticket_requests()[1].files_root.is_empty());
    assert!(!h.state().viewer_ticket_requests()[1].audio_uplink);
    assert!(!h.state().viewer_ticket_requests()[1].clipboard);
}

#[tokio::test]
async fn control_pages_share_one_identity_after_a_hand_back() {
    let h = Harness::start().await;
    let epoch = h.take(h.id).await;
    let _first = h.open_page_for().await;
    let hand_back = h.hand_back(h.id, epoch).await;
    assert_eq!(hand_back.status, 200, "hand back: {}", hand_back.text());
    let _epoch = h.take(h.id).await;
    let _second = h.open_page_for().await;
    let tickets = h.state().viewer_ticket_requests();
    assert_eq!(tickets.len(), 2);
    assert_eq!(tickets[0].principal_id.as_deref(), Some("pasokon-person"));
    assert_eq!(tickets[0].principal_id, tickets[1].principal_id);
}
