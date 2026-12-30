//! Extracted from `livetest.rs` (agent-efficiency split): same scenario code, smaller
//! file to read. Items are `pub(super)`; `super` re-exports them for the entry points.

use super::scenarios::*;
use super::*;

pub(super) fn run_ai_foundation(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.saved");
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);

    // ---- unconfigured: the entry says so, opens the sub-view, and sends nothing ------------
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let status = driver::named_text(&QString::from("aiSettingsStatus"), 0).to_string();
    let no_provider_listener = TcpListener::bind("127.0.0.1:0").expect("a quiet listener");
    no_provider_listener
        .set_nonblocking(true)
        .expect("non-blocking listener");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiBackButton");
    let missing = driver::named_text(&QString::from("aiProviderMissing"), 0).to_string();
    let path_line = driver::named_text(&QString::from("aiProviderPath"), 0).to_string();
    let open_folder = driver::visible(&QString::from("aiProviderOpenFolder"));
    let no_test_button = !driver::visible(&QString::from("aiTestConnection"));
    shot("ai-01-unconfigured");
    check(
        "AI entry and sub-view show the unconfigured state with its expected path",
        status == "No provider configured."
            && missing == "No provider configured"
            && path_line.ends_with("lognotes-ai.json")
            && open_folder
            && no_test_button
            && driver::focus_name().to_string() == "aiBackButton",
        format!(
            "status={status:?} missing={missing:?} path={path_line:?} open={open_folder} no_test={no_test_button} focus={}",
            driver::focus_name()
        ),
    );
    // Toggles remain configurable and nothing is sent: point the config at the fake listener's
    // port, then flip a feature switch and assert the listener saw zero connections.
    let quiet_port = no_provider_listener
        .local_addr()
        .expect("quiet address")
        .port();
    write_ai_config(root, quiet_port, "quiet-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 420.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    driver::settle();
    let toggled_on = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    driver::settle();
    let toggled_off = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(false);
    let no_connection = no_provider_listener.accept().is_err();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiFeaturesButton");
    check(
        "toggles stay configurable and make no request to the configured listener",
        toggled_on
            && toggled_off
            && no_connection
            && driver::focus_name().to_string() == "aiFeaturesButton",
        format!(
            "on={toggled_on} off={toggled_off} no_connection={no_connection} focus={}",
            driver::focus_name()
        ),
    );

    // ---- invalid file: ConfigError verbatim, no Test button -------------------------------
    std::fs::write(&config_path, "{ not json").expect("write invalid AI config");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let expected_error = lognotes_core::Config::load(&config_path)
        .expect_err("invalid config")
        .to_string();
    let shown_error = driver::named_text(&QString::from("aiProviderError"), 0).to_string();
    check(
        "an invalid provider file shows its ConfigError sentence verbatim",
        shown_error == expected_error && !driver::visible(&QString::from("aiTestConnection")),
        format!("shown={shown_error:?} expected={expected_error:?}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();

    // ---- valid file: host + model, never headers or keys; Test connection -----------------
    let probe = start_ai_probe_stub();
    write_ai_config(root, probe.port, "ai-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let provider_line = driver::named_text(&QString::from("aiProviderLine"), 0).to_string();
    let state_text = driver::journal_property(&QString::from("ai_state")).to_string();
    let provider_clean = !state_text.contains("livetest-secret")
        && !state_text.contains("Authorization")
        && !state_text.contains("x-ai-session");
    driver::click_named(&QString::from("aiTestConnection"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiTestStatus"), 0)
            .to_string()
            .starts_with("Connected · ")
    });
    let connected = driver::named_text(&QString::from("aiTestStatus"), 0).to_string();
    let first_request = probe
        .seen
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap_or_default();
    let first_body: Value = first_request
        .split_once("\r\n\r\n")
        .and_then(|(_, body)| serde_json::from_str(body).ok())
        .unwrap_or(Value::Null);
    let json_mode = first_body
        .pointer("/response_format/type")
        .and_then(Value::as_str)
        == Some("json_object");
    let token_cap = first_body.get("max_tokens").and_then(Value::as_u64) == Some(16);
    shot("ai-02-connected");
    driver::click_named(&QString::from("aiTestConnection"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiTestStatus"), 0)
            .to_string()
            .starts_with("the model refused")
    });
    let failed = driver::named_text(&QString::from("aiTestStatus"), 0).to_string();
    let _ = probe.seen.recv_timeout(std::time::Duration::from_secs(5));
    check(
        "valid provider shows host and model without headers; Test connection speaks JSON mode and reports errors",
        provider_line == format!("Provider: 127.0.0.1:{} · ai-model", probe.port)
            && provider_clean
            && connected.starts_with("Connected · ")
            && json_mode
            && token_cap
            && failed == "the model refused the credentials (401): bad key",
        format!(
            "line={provider_line:?} clean={provider_clean} connected={connected:?} json={json_mode} cap={token_cap} failed={failed:?}"
        ),
    );

    // ---- session_id: normal field with a session block, inert caption without one --------
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSessionField_day_close")));
    let session_field = driver::visible(&QString::from("aiSessionField_day_close"));
    let session_inert_off = !driver::visible(&QString::from("aiSessionInert_day_close"));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    write_ai_config(root, probe.port, "ai-model", false);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSessionInert_day_close")));
    let inert_text = driver::named_text(&QString::from("aiSessionInert_day_close"), 0).to_string();
    let session_field_off = !driver::visible(&QString::from("aiSessionField_day_close"));
    check(
        "session_id is a field with a session block and an inert caption without one",
        session_field
            && session_inert_off
            && session_field_off
            && inert_text
                == "No session header configured in lognotes-ai.json — this setting has no effect",
        format!(
            "field={session_field} inert_off={session_inert_off} field_off={session_field_off} text={inert_text:?}"
        ),
    );
    // Restore the session block for the remaining checks.
    write_ai_config(root, probe.port, "ai-model", true);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();

    // ---- feature rows and schema-driven dummy controls ------------------------------------
    let day_close = ai_feature("day_close");
    let privacy = driver::named_text(&QString::from("aiFeaturePrivacy_day_close"), 0).to_string();
    let switch_role = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("role"),
    )
    .to_string();
    let switch_name = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let switch_checked = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    check(
        "feature rows carry blurb, what leaves the machine and a labelled switch",
        day_close.get("title").and_then(Value::as_str) == Some("Day close")
            && privacy.contains("What leaves the machine:")
            && privacy.contains(
                "the day's blocks, plus its open scheduled tasks (due or overdue on that day).",
            )
            && switch_name == "Day close"
            && switch_checked == "false"
            && switch_role == "135",
        format!(
            "privacy={privacy:?} role={switch_role} name={switch_name:?} checked={switch_checked}"
        ),
    );

    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    let controls_present = driver::visible(&QString::from("aiSetting_dummy_preview_flag_control"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_label_field"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_limit_inc"))
        && driver::visible(&QString::from("aiSetting_dummy_preview_style_option_full"))
        && driver::visible(&QString::from(
            "aiSetting_dummy_preview_schedule_mode_weekly",
        ))
        && driver::visible(&QString::from("aiScheduleTime_dummy_preview"))
        && driver::visible(&QString::from("aiListAdd_dummy_preview_tags"));
    check(
        "the dummy feature renders every schema control from data",
        controls_present,
        format!("present={controls_present}"),
    );

    driver::click_named(&QString::from("aiSetting_dummy_preview_flag_control"), 0);
    driver::settle();
    wait_until(|| ai_setting("dummy_preview", "flag") == json!(true));
    driver::click_named(&QString::from("aiSetting_dummy_preview_label_field"), 0);
    driver::settle();
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("hello"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| ai_setting("dummy_preview", "label") == json!("hello"));
    driver::click_named(&QString::from("aiSetting_dummy_preview_limit_inc"), 0);
    wait_until(|| ai_setting("dummy_preview", "limit") == json!(6));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_style_option_full"),
        0,
    );
    wait_until(|| ai_setting("dummy_preview", "style") == json!("full"));
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_schedule_mode_weekly"),
        0,
    );
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/mode")
            .and_then(Value::as_str)
            == Some("weekly")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(
        &QString::from("aiSetting_dummy_preview_schedule_day_wed"),
        0,
    );
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/day")
            .and_then(Value::as_str)
            == Some("wed")
    });
    driver::click_named(&QString::from("aiScheduleTime_dummy_preview"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("07:30"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        ai_setting("dummy_preview", "schedule")
            .pointer("/time")
            .and_then(Value::as_str)
            == Some("07:30")
    });
    // Malformed time is refused with the inline message and the old value stays.
    driver::click_named(&QString::from("aiScheduleTime_dummy_preview"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("7:3"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::named_text(&QString::from("aiScheduleTimeError_dummy_preview"), 0).to_string()
            == "Write the time as 24 hours, like 07:30."
    });
    let old_time = ai_setting("dummy_preview", "schedule")
        .pointer("/time")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::click_named(&QString::from("aiListAdd_dummy_preview_tags"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiListField_dummy_preview_tags");
    let list_focus = driver::focus_name().to_string();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::type_text(&QString::from("extra"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        ai_setting("dummy_preview", "tags")
            .as_array()
            .is_some_and(|tags| tags.iter().any(|tag| tag == "extra"))
    });
    let list_saved = ai_setting("dummy_preview", "tags")
        .as_array()
        .is_some_and(|tags| tags.iter().any(|tag| tag == "extra"));
    shot("ai-03-settings");
    check(
        "schema controls save and malformed schedule time is refused inline",
        ai_setting("dummy_preview", "flag") == json!(true)
            && ai_setting("dummy_preview", "label") == json!("hello")
            && ai_setting("dummy_preview", "limit") == json!(6)
            && ai_setting("dummy_preview", "style") == json!("full")
            && old_time == "07:30"
            && list_saved
            && list_focus == "aiListField_dummy_preview_tags",
        format!(
            "time={old_time:?} list={list_saved} focus={list_focus:?} label={:?}",
            ai_setting("dummy_preview", "label")
        ),
    );
    // Reopening the sub-view re-renders the persisted values.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_dummy_preview_label_field")));
    wait_until(|| driver::visible(&QString::from("aiScheduleTime_dummy_preview")));
    let reopened_text =
        driver::named_text(&QString::from("aiSetting_dummy_preview_label_field"), 0).to_string();
    let reopened_time =
        driver::named_text(&QString::from("aiScheduleTime_dummy_preview"), 0).to_string();
    check(
        "schema control values persist after reopening the sub-view",
        reopened_text == "hello" && reopened_time == "07:30",
        format!("label={reopened_text:?} time={reopened_time:?}"),
    );

    // ---- purge captions and modal ---------------------------------------------------------
    // Collapse dummy and scroll to day_close and dump.
    driver::click_named(&QString::from("aiFeatureSettings_dummy_preview"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let dump_caption_before =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_dump"), 0).to_string();
    let day_caption_before =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_day_close"), 0).to_string();
    driver::click_named(&QString::from("aiFeatureSwitch_dump"), 0);
    driver::settle();
    let dump_off_no_modal = !driver::visible(&QString::from("aiPurgeDialog"))
        && ai_feature("dump").get("enabled").and_then(Value::as_bool) == Some(false);
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let day_caption_pending =
        driver::named_text(&QString::from("aiFeaturePurgeCaption_day_close"), 0).to_string();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let modal_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    let modal_open = driver::visible(&QString::from("aiPurgeContent"));
    shot("ai-04-purge-modal");
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let cancel_kept = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let status_after_purge =
        driver::named_text(&QString::from("aiFeatureStatus_day_close"), 0).to_string();
    let run_log_kept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        !store.ai_run_log().expect("run log").is_empty()
    };
    check(
        "purge captions and modal follow badge_source and unaccepted pending counts",
        dump_caption_before.contains("keeps no results waiting")
            && day_caption_before
                == "Turning this off deletes any unreviewed results from this feature."
            && dump_off_no_modal
            && day_caption_pending == "1 unreviewed result will be deleted if you turn this off."
            && modal_open
            && modal_body
                == "1 unreviewed result from Day close will be deleted. Your notes, accepted results and run history stay."
            && cancel_kept
            && status_after_purge == "Off. 1 unreviewed result deleted."
            && run_log_kept,
        format!(
            "dump_before={dump_caption_before:?} day_before={day_caption_before:?} dump_off={dump_off_no_modal} day_pending={day_caption_pending:?} modal={modal_open} body={modal_body:?} kept={cancel_kept} status={status_after_purge:?} log={run_log_kept}"
        ),
    );

    // Master switch modal only when a badge_source != none feature is on and pending > 0.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    let master_caption = driver::named_text(&QString::from("aiMasterCaption"), 0).to_string();
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let master_modal_title = driver::named_string(
        &QString::from("aiPurgeContent"),
        &QString::from("dialogTitle"),
    )
    .to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let master_kept = ai_state().get("enabled").and_then(Value::as_bool) == Some(true);
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let master_status = driver::named_text(&QString::from("aiMasterStatus"), 0).to_string();
    let master_hint = driver::visible(&QString::from("aiMasterOffHint"));
    let feature_disabled = driver::accessible(
        &QString::from("aiFeatureSwitch_day_close"),
        0,
        &QString::from("disabled"),
    )
    .to_string()
        == "true";
    check(
        "master purge modal appears only with pending results from a badge feature that is on",
        master_caption.contains("1 unreviewed result will be deleted.")
            && master_modal_title == "Turn off AI features?"
            && master_kept
            && master_status == "Off. 1 unreviewed result deleted."
            && master_hint
            && feature_disabled,
        format!(
            "caption={master_caption:?} title={master_modal_title:?} kept={master_kept} status={master_status:?} hint={master_hint} disabled={feature_disabled}"
        ),
    );
    driver::click_named(&QString::from("aiMasterSwitch"), 0);
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    // Leaving one prepared result waiting shows it under WAITING FOR REVIEW in the sub-view.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("pending"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiWaitingLabel")));
    let waiting_label = driver::named_text(&QString::from("aiWaitingLabel"), 0).to_string();
    let waiting_review = driver::visible(&QString::from("aiWaitingReview"));
    shot("ai-05-waiting-review");
    check(
        "the sub-view lists a prepared result under WAITING FOR REVIEW",
        waiting_label.starts_with("Day close · ") && waiting_review,
        format!("label={waiting_label:?} review={waiting_review}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // ---- pending result row, waiting list, and rejecting removes the row -----------------
    wait_until(|| driver::visible(&QString::from("aiPendingStripLabel")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    let no_auto_dialog = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiFixtureBody"));
    shot("ai-05-pending-strip");
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiFixtureBody")));
    let pending_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let focus_body = driver::focus_name().to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| {
        ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
            && !driver::visible(&QString::from("aiFixtureBody"))
    });
    let strip_gone = !driver::visible(&QString::from("aiPendingStripLabel"));
    check(
        "a pending run never auto-opens; the strip opens it and rejecting removes the row",
        strip_text == "AI · Day close is ready to review"
            && no_auto_dialog
            && pending_title.starts_with("Day close · ")
            && strip_gone,
        format!(
            "strip={strip_text:?} no_auto={no_auto_dialog} title={pending_title:?} focus={focus_body:?} gone={strip_gone}"
        ),
    );

    // ---- confirm before sending, frame states, counters, errors and tree-line body --------
    let run_log_before = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store.ai_run_log().expect("run log").len()
    };
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("confirm"));
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret");
    shot("ai-06-confirm");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    let run_log_after_cancel = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store.ai_run_log().expect("run log").len()
    };
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("confirm"));
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let sent_result = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "confirm before sending shows the exact pre-send line; Cancel writes no row and Send shows the result",
        confirm_line
            == format!(
                "Sending 42 blocks from 2026-12-22 to 2026-12-28 to 127.0.0.1:{} · ai-model.",
                probe.port
            )
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && run_log_before == run_log_after_cancel
            && sent_result == "Closed the day.",
        format!(
            "line={confirm_line:?} focus={confirm_focus} clean={confirm_clean} rows={run_log_before}/{run_log_after_cancel} result={sent_result:?}"
        ),
    );

    // Counters: fixed order, units, zeros omitted, days 0 form.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("counters"));
    wait_until(|| driver::visible(&QString::from("aiCounters")));
    let counters = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::call_journal(
        &QString::from("ai_fixture"),
        &QString::from("counters_days_zero"),
    );
    wait_until(|| driver::visible(&QString::from("aiCounters")));
    let counters_zero_days = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "validation counters render in fixed order with fixed units",
        counters
            == "dropped: 2 items · capped: 1 item · input truncated: 3 blocks across 2 days not sent"
            && counters_zero_days == "input truncated: 3 blocks not sent",
        format!("counters={counters:?} zero_days={counters_zero_days:?}"),
    );

    // Error state: sentence, raw reply, Copy/Copied.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("error"));
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let error_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let raw_text = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let copied = driver::named_text(&QString::from("aiCopy"), 0).to_string();
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("aiCopy"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "the error state shows the FetchError sentence, raw reply and Copy/Copied",
        error_text == "the model refused the credentials (401): bad key"
            && !raw_text.is_empty()
            && copied == "Copied"
            && copy_reset == "Copy",
        format!("error={error_text:?} raw={raw_text:?} copied={copied:?} reset={copy_reset:?}"),
    );

    // Tree-line body: badge, citations and accessible name; parent uncheck cascades.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("tree"));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        let focus = driver::focus_name().to_string();
        focus == "aiTreeList" || focus == "aiTreeRow"
    });
    let tree_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let tree_focus = driver::focus_name().to_string();
    let row_name =
        driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name")).to_string();
    let badge_visible = driver::named_text(&QString::from("aiTreeBadgeText"), 0).to_string();
    let citations_visible = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    driver::press_key(key::SPACE, modifier::NONE);
    driver::settle();
    let after_parent_uncheck = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let sheet_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|value| value.get("generation").and_then(Value::as_u64))
    .unwrap_or(1);
    // A stale accept (older generation) is ignored while the sheet stays open.
    let stale_call = QString::from(format!("[{}]", sheet_generation.saturating_sub(1)).as_str());
    driver::call_host(&QString::from("aiSheetAccept"), &stale_call);
    driver::wait_ms(150);
    let stale_ignored = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    shot("ai-07-tree-fixture");
    check(
        "the shared frame hosts the tree-line body with badges, citations and cascade",
        tree_title.starts_with("Preview feature · ")
            && (tree_focus == "aiTreeList" || tree_focus == "aiTreeRow")
            && row_name.contains("Parent task")
            && row_name.contains("TODO")
            && row_name.contains("new")
            && row_name.contains("[[2026-12-27]]")
            && badge_visible == "new"
            && citations_visible == "[[2026-12-27]] [[2026-12-28]]"
            && after_parent_uncheck == "1 of 3 selected"
            && stale_ignored,
        format!(
            "title={tree_title:?} focus={tree_focus:?} row={row_name:?} badge={badge_visible:?} citations={citations_visible:?} count={after_parent_uncheck:?} stale_ignored={stale_ignored}"
        ),
    );

    // Feature-owned body fixture in the same frame: visible while open, with zero selection
    // leaving Accept disabled and explaining why.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("body"));
    wait_until(|| driver::visible(&QString::from("aiFixtureBody")));
    let body_visible = driver::visible(&QString::from("aiFixtureBody"));
    let body_text = driver::named_text(&QString::from("aiFixtureBodyText"), 0).to_string();
    let accept_disabled =
        driver::accessible(&QString::from("aiAccept"), 0, &QString::from("disabled")).to_string();
    let accept_description =
        driver::accessible(&QString::from("aiAccept"), 0, &QString::from("description"))
            .to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let body_closed = !driver::visible(&QString::from("aiFixtureBody"));
    check(
        "the shared frame hosts a feature-owned body fixture and disables empty Accept",
        body_visible
            && body_text.contains("Editable rows")
            && body_closed
            && accept_disabled == "true"
            && accept_description == "Nothing is selected.",
        format!(
            "visible={body_visible} text={body_text:?} closed={body_closed} disabled={accept_disabled} description={accept_description:?}"
        ),
    );

    // Empty result has no body and reduces its actions to Close, focused first.
    driver::call_journal(&QString::from("ai_fixture"), &QString::from("empty"));
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    wait_until(|| driver::focus_name().to_string() == "aiResultClose");
    let empty_close = driver::visible(&QString::from("aiResultClose"));
    let empty_focus = driver::focus_name().to_string();
    let empty_no_body = !driver::visible(&QString::from("aiFixtureBody"))
        && !driver::visible(&QString::from("aiAccept"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "an empty result shows Close as its only action and focuses it",
        empty_close && empty_focus == "aiResultClose" && empty_no_body,
        format!("close={empty_close} focus={empty_focus:?} no_body={empty_no_body}"),
    );

    // Restore the original config for the remaining scenarios.
    let _ = std::fs::rename(&saved_config, &config_path);
}

pub(super) fn run_day_close(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.dayclose-saved");
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "day-close-model", true);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let today_date = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d").expect("today parses");
    let tomorrow = (today_date + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let yesterday = (today_date - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }

    // Open Settings so the provider state is read from the new config file, and make sure Day close
    // starts off for the hidden-entry check.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    if ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
        wait_until(|| {
            ai_feature("day_close")
                .get("enabled")
                .and_then(Value::as_bool)
                == Some(false)
        });
    }
    let provider_valid = ai_state()
        .pointer("/provider/status")
        .and_then(Value::as_str)
        == Some("valid");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // Seed two agenda rows and a generated task for the standup dedupe/check.
    let (review_block, first_source) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open the day close store");
        let planning = store
            .ensure_page("Day Close Planning")
            .expect("planning page");
        let review = store
            .insert_block(planning, None, "Review the archive PR")
            .expect("review task");
        store
            .set_scheduled(review, Some(&yesterday))
            .expect("schedule review");
        let file = store
            .insert_block(planning, None, "File the expense report")
            .expect("file task");
        store
            .set_scheduled(file, Some(&tomorrow))
            .expect("schedule file");
        let journal = store.ensure_journal_page(&today).expect("today page");
        let generated_root = store
            .insert_block(journal, None, "[ai] Open threads")
            .expect("generated root");
        let generated = store
            .insert_block(journal, None, "Generated agenda secret")
            .expect("generated task");
        store.indent(generated).expect("indent generated task");
        store
            .set_scheduled(generated, Some(&yesterday))
            .expect("schedule generated task");
        let _ = generated_root;
        let scope = lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &today)
            .expect("day close scope");
        let first = scope
            .sources
            .iter()
            .position(|source| source.kind == lognotes_core::ai::day_close::SourceKind::DayBlock)
            .map(|index| format!("b{}", index + 1))
            .expect("a human block on today");
        (review, first)
    };
    let scope = {
        let store = Store::open(root.join("lognotes.db")).expect("open the day close store");
        lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &today)
            .expect("day close scope")
    };
    let review_source = format!(
        "b{}",
        scope
            .sources
            .iter()
            .position(|source| source.block_id == review_block)
            .expect("review source")
            + 1
    );
    let expected_confirm =
        scope.confirm_line(&format!("127.0.0.1:{}", stub.port), "day-close-model");

    // ---- feature off: no button, no /close in help -----------------------------------------
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::row_count() > 1);
    driver::settle();
    let off_button_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let off_help_has_close = shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let off_slash_menu = driver::visible(&QString::from("slashMenu"));
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    driver::wait_ms(400);
    shot("ai-10-day-close-off");
    check(
        "with Day close off there is no heading button, no slash entry and no /close help line",
        provider_valid && off_button_hidden && !off_help_has_close && !off_slash_menu,
        format!(
            "provider={provider_valid} button_hidden={off_button_hidden} help={off_help_has_close} slash={off_slash_menu}"
        ),
    );

    // Enable Day close in Settings and confirm the entry points appear.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });

    // ---- Settings values, and the expanded Day close controls ------------------------------
    let feature = ai_feature("day_close");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let budget = setting("budget_kib");
    let schedule_value = setting("schedule");
    let settings_shape_ok = feature.get("blurb").and_then(Value::as_str)
        == Some(
            "Closes a day into what moved, what is blocked, decisions and what tomorrow starts with.",
        )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the day's blocks, plus its open scheduled tasks (due or overdue on that day).",
            )
        && feature.get("default_model_hint").and_then(Value::as_str)
            == Some("A quick model is enough for one day.")
        && budget.get("label").and_then(Value::as_str) == Some("Input budget")
        && budget.get("unit").and_then(Value::as_str) == Some("KiB")
        && budget.get("value") == Some(&json!(24))
        && budget.get("min").and_then(Value::as_f64) == Some(4.0)
        && budget.get("max").and_then(Value::as_f64) == Some(128.0)
        && budget.get("step").and_then(Value::as_f64) == Some(4.0)
        && budget.get("description").and_then(Value::as_str)
            == Some("Largest scope sent to the model. Above it the close stops and sends nothing.")
        && setting("moved").get("value") == Some(&json!(true))
        && setting("blocked").get("value") == Some(&json!(true))
        && setting("decisions").get("value") == Some(&json!(true))
        && setting("tomorrow").get("value") == Some(&json!(true))
        && setting("max_items").get("label").and_then(Value::as_str) == Some("Items per section")
        && setting("max_items").get("value") == Some(&json!(5))
        && setting("max_items").get("min").and_then(Value::as_f64) == Some(1.0)
        && setting("max_items").get("max").and_then(Value::as_f64) == Some(20.0)
        && setting("max_items").get("step").and_then(Value::as_f64) == Some(1.0)
        && setting("max_items")
            .get("description")
            .and_then(Value::as_str)
            == Some("Most lines the model may return in each section.")
        && setting("standup").get("label").and_then(Value::as_str) == Some("Copy standup button")
        && setting("standup").get("value") == Some(&json!(true))
        && setting("standup")
            .get("description")
            .and_then(Value::as_str)
            == Some("Offer Copy standup in the sheet and on the written close.")
        && schedule_value.get("value")
            == Some(&json!({"mode": "manual", "day": "mon", "time": "18:30"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc")));
    let expanded_controls = driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc"))
        && driver::visible(&QString::from("aiSetting_day_close_moved_control"))
        && driver::visible(&QString::from("aiSetting_day_close_blocked_control"))
        && driver::visible(&QString::from("aiSetting_day_close_decisions_control"))
        && driver::visible(&QString::from("aiSetting_day_close_tomorrow_control"))
        && driver::visible(&QString::from("aiSetting_day_close_max_items_inc"))
        && driver::visible(&QString::from("aiSetting_day_close_standup_control"))
        && driver::visible(&QString::from("aiScheduleTime_day_close"));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    driver::click_named(&QString::from("aiSetting_day_close_budget_kib_inc"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                    .and_then(|s| s.get("value"))
                    .and_then(Value::as_u64)
            })
            == Some(28)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_day_close"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_day_close_budget_kib_inc")));
    let budget_after_reopen = ai_feature("day_close")
        .pointer("/settings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                .and_then(|s| s.get("value"))
                .and_then(Value::as_u64)
        })
        == Some(28);
    driver::click_named(&QString::from("aiSetting_day_close_budget_kib_dec"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                    .and_then(|s| s.get("value"))
                    .and_then(Value::as_u64)
            })
            == Some(24)
    });
    let budget_final = ai_feature("day_close")
        .pointer("/settings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|s| s.get("key").and_then(Value::as_str) == Some("budget_kib"))
                .and_then(|s| s.get("value"))
                .and_then(Value::as_u64)
        })
        == Some(24);
    shot("ai-11-day-close-settings");
    check(
        "the expanded Day close settings render every schema control and values persist",
        settings_shape_ok && expanded_controls && budget_after_reopen && budget_final,
        format!(
            "shape={settings_shape_ok} controls={expanded_controls} reopened={budget_after_reopen} final={budget_final}"
        ),
    );

    // ---- manual /close, confirm, result, partial notice, standup copy, accept, undo ------------
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    // ---- scheduled daily run: pending behind the strip, purge modal, accept from pending ----
    // A time two minutes ahead makes the latest due period deterministic: normally yesterday;
    // in the last two minutes of the day it is today.
    let now_local = chrono::Local::now();
    let schedule_time = (now_local + chrono::Duration::minutes(2))
        .format("%H:%M")
        .to_string();
    let now_hm = now_local.format("%H:%M").to_string();
    let scheduled_day = if schedule_time > now_hm {
        yesterday.clone()
    } else {
        today.clone()
    };
    {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let _ = lognotes_core::ai::day_close::DayCloseScope::assemble(&store, &scheduled_day)
            .expect("scheduled scope");
    }
    let scheduled_source = "b1".to_string();
    let time_setting = format!(r#"["ai.feature.day_close.schedule.time","{schedule_time}"]"#);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(time_setting.as_str()),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("schedule")
                        && setting.pointer("/value/time").and_then(Value::as_str)
                            == Some(schedule_time.as_str())
                })
            })
    });
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.schedule.mode","daily"]"#),
    );
    let expected_daily_summary = format!("Runs daily at {schedule_time} and sends without asking.");
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some(expected_daily_summary.as_str())
    });
    let daily_summary = ai_feature("day_close")
        .pointer("/schedule/summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_reply = format!(
        r#"{{"moved":[{{"text":"Scheduled close line","citations":["{scheduled_source}"]}}],"blocked":[],"decisions":[],"tomorrow":[]}}"#
    );
    let _ = stub.request_count();

    // A scheduled run whose provider request is in flight when the feature or the master switch
    // turns off must discard its late result and leave no pending close behind.
    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let late_feature_seen = stub.wait_for_request(std::time::Duration::from_secs(5));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::wait_ms(900);
    driver::settle();
    let late_feature_requests = usize::from(late_feature_seen) + stub.request_count();
    let late_feature_clean = ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
        && Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let pending_clean = store
                    .ai_pending_runs()
                    .ok()?
                    .iter()
                    .all(|pending| pending.feature != "day_close");
                let rows = store.ai_run_log().ok()?;
                let rows_clean = rows.iter().all(|row| {
                    !(row.feature == "day_close"
                        && row.period == scheduled_day
                        && row.accepted_at.is_none())
                });
                Some(pending_clean && rows_clean)
            })
            .unwrap_or(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.enabled","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();

    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let late_master_seen = stub.wait_for_request(std::time::Duration::from_secs(5));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::wait_ms(900);
    driver::settle();
    let late_master_requests = usize::from(late_master_seen) + stub.request_count();
    let late_master_clean = ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
        && Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let rows = store.ai_run_log().ok()?;
                Some(rows.iter().all(|row| {
                    !(row.feature == "day_close"
                        && row.period == scheduled_day
                        && row.accepted_at.is_none())
                }))
            })
            .unwrap_or(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(true)
            && ai_state()
                .pointer("/provider/status")
                .and_then(Value::as_str)
                == Some("valid")
    });
    driver::settle();
    check(
        "a scheduled run finishing after feature or master off leaves no pending close",
        late_feature_requests == 1
            && late_master_requests == 1
            && late_feature_clean
            && late_master_clean,
        format!(
            "feature_req={late_feature_requests} feature_clean={late_feature_clean} master_req={late_master_requests} master_clean={late_master_clean}"
        ),
    );

    stub.push(&scheduled_reply);
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let pending_entry = ai_state()
        .get("pending_runs")
        .and_then(Value::as_array)
        .and_then(|runs| runs.first())
        .cloned()
        .unwrap_or(Value::Null);
    let pending_label = pending_entry
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pending_badge = ai_feature("day_close")
        .get("badge_count")
        .and_then(Value::as_u64)
        == Some(1);
    let no_auto_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    // Turning Day close off with a pending close shows the shared purge modal; Cancel keeps it.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let kept_after_cancel = ai_feature("day_close")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    // Confirm purge: pending deleted and feature off.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let purged_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close" && row.outcome == lognotes_core::RunOutcome::Purged
            })
        })
        .is_some();
    let purged_hidden = !driver::visible(&QString::from("aiPendingStrip"));
    // Re-enable Day close; the purged slot reopens and prepares a new pending close.
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    stub.push(&scheduled_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let no_auto_sheet_2 = !driver::visible(&QString::from("aiTreeList"));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let pending_sheet_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let scheduled_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &scheduled_day).ok())
        .unwrap_or_default();
    let scheduled_accepted = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close"
                    && row.period == scheduled_day
                    && row.accepted_at.is_some()
                    && row.complete == Some(true)
            })
        })
        .is_some();
    shot("ai-18-day-close-scheduled");
    check(
        "scheduled runs prepare a pending close behind the strip, purge with the modal, and accept on click",
        pending_label == format!("Day close · {}", short_date_label(&scheduled_day))
            && pending_badge
            && no_auto_sheet
            && strip_text == "AI · Day close is ready to review"
            && purge_body
                == "1 unreviewed result from Day close will be deleted. Your notes, accepted results and run history stay."
            && kept_after_cancel
            && purged_row
            && purged_hidden
            && daily_summary == format!("Runs daily at {schedule_time} and sends without asking.")
            && no_auto_sheet_2
            && pending_sheet_title == day_close_title(&scheduled_day)
            && scheduled_roots.len() == 1
            && scheduled_accepted,
        format!(
            "label={pending_label:?} badge={pending_badge} auto={no_auto_sheet} strip={strip_text:?} purge={purge_body:?} kept={kept_after_cancel} purged={purged_row} hidden={purged_hidden} summary={daily_summary:?} auto2={no_auto_sheet_2} title={pending_sheet_title:?} roots={scheduled_roots:?} accepted={scheduled_accepted}"
        ),
    );

    // Copy standup from the written close root, using that root's own day (an older day than today).
    let scheduled_date =
        chrono::NaiveDate::parse_from_str(&scheduled_day, "%Y-%m-%d").expect("scheduled date");
    let scheduled_morning = (scheduled_date + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    driver::call_journal(&QString::from("open_page"), &QString::from(&scheduled_day));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == scheduled_day
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_copy_name = driver::accessible(
        &QString::from("dayCloseCopyStandup"),
        0,
        &QString::from("name"),
    )
    .to_string();
    driver::click_named(&QString::from("dayCloseCopyStandup"), 0);
    let expected_root_note = format!(
        "Copied standup for the morning of {scheduled_morning} (day closed: {scheduled_day})."
    );
    wait_until(|| {
        driver::journal_property(&QString::from("note")).to_string() == expected_root_note
    });
    let root_clipboard = driver::clipboard_text().to_string();
    let root_note = driver::journal_property(&QString::from("note")).to_string();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                })
            })
    });
    driver::settle();
    wait_until(|| !driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_hidden_without_standup = !driver::visible(&QString::from("dayCloseCopyStandup"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                })
            })
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseCopyStandup")));
    let root_shown_with_standup = driver::visible(&QString::from("dayCloseCopyStandup"));
    shot("ai-18b-day-close-root-standup");
    check(
        "Copy standup on a written root uses that root's day and hides when the setting is off",
        root_copy_name == format!("Copy standup for {scheduled_morning}")
            && root_clipboard.starts_with("Yesterday: Scheduled close line\nToday: ")
            && root_note == expected_root_note
            && root_hidden_without_standup
            && root_shown_with_standup,
        format!(
            "name={root_copy_name:?} clipboard={root_clipboard:?} note={root_note:?} expected={expected_root_note:?} hidden={root_hidden_without_standup} shown={root_shown_with_standup}"
        ),
    );
    let _ = stub.request_count();
    if scheduled_day == today {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for root in lognotes_core::ai::day_close::close_roots(&store, &today).expect("today roots")
        {
            store.delete_block(root).expect("clear scheduled close");
        }
    }

    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let entry_point_visible = driver::visible(&QString::from("dayCloseButton"));

    // Master switch off, and a provider config that goes missing, both hide the entry points.
    let config_path = root.join("lognotes-ai.json");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let master_off_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(400);
    let master_off_help_hidden = !shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| {
        ai_state().get("enabled").and_then(Value::as_bool) == Some(true)
            && ai_state()
                .pointer("/provider/status")
                .and_then(Value::as_str)
                == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::settle();
    let master_restored = driver::visible(&QString::from("dayCloseButton"));
    let hidden_config = root.join("lognotes-ai.json.provider-hidden");
    std::fs::rename(&config_path, &hidden_config).expect("hide the provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let provider_missing_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    std::fs::rename(&hidden_config, &config_path).expect("restore the provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::settle();
    let provider_restored = driver::visible(&QString::from("dayCloseButton"));
    check(
        "master off and a missing provider hide the button, chip and help line, then restore them",
        entry_point_visible
            && master_off_hidden
            && master_off_help_hidden
            && master_restored
            && provider_missing_hidden
            && provider_restored,
        format!(
            "before={entry_point_visible} master_off={master_off_hidden} master_help={master_off_help_hidden} master_back={master_restored} provider_missing={provider_missing_hidden} provider_back={provider_restored}"
        ),
    );

    // The journal column's day heading is the other button entry point.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let journal_button = driver::visible(&QString::from("dayCloseButton"));
    let journal_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let journal_description = driver::accessible(
        &QString::from("dayCloseButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "dayCloseButton");
    driver::settle();
    let journal_heading_focus = driver::focus_name().to_string();
    check(
        "the journal column day heading offers Close the day and returns focus after Cancel",
        journal_button
            && journal_name == format!("Close the day for {}", long_date_label(&today))
            && journal_description == "With AI. Drafts the day's close; same as /close."
            && journal_heading_focus == "dayCloseButton",
        format!(
            "button={journal_button} name={journal_name:?} desc={journal_description:?} focus={journal_heading_focus:?}"
        ),
    );

    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    let heading_button = driver::visible(&QString::from("dayCloseButton"));
    let heading_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let heading_description = driver::accessible(
        &QString::from("dayCloseButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let on_help_has_close = shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    wait_until(|| driver::visible(&QString::from("slashMenu")));
    let slash_name =
        driver::accessible(&QString::from("slashRow"), 0, &QString::from("name")).to_string();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let confirm_focus = driver::focus_name().to_string();
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret");
    shot("ai-12-day-close-confirm");
    let rows_before_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    let requests_after_cancel = stub.request_count();
    check(
        "with Day close on the button, /close, confirm line and Cancel before any request work",
        heading_button
            && heading_name == format!("Close the day for {}", long_date_label(&today))
            && heading_description == "With AI. Drafts the day's close; same as /close."
            && on_help_has_close
            && slash_name == "Close the day"
            && confirm_line == expected_confirm
            && confirm_title == day_close_title(&today)
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && rows_before_cancel == rows_after_cancel
            && requests_after_cancel == 0,
        format!(
            "button={heading_button} name={heading_name:?} desc={heading_description:?} help={on_help_has_close} slash={slash_name:?} line={confirm_line:?} expected={expected_confirm:?} title={confirm_title:?} focus={confirm_focus:?} clean={confirm_clean} rows={rows_before_cancel}/{rows_after_cancel} req={requests_after_cancel}"
        ),
    );

    let first_reply = format!(
        r#"{{"moved":[{{"text":"Shipped the day close","citations":["{first_source}"]}}],"blocked":[{{"text":"Waiting on infra","citations":["{first_source}"]}}],"decisions":[{{"text":"Keep the standup local","citations":["{first_source}"]}}],"tomorrow":[{{"text":"Review the archive PR","citations":["{review_source}"]}}]}}"#
    );
    stub.push(&first_reply);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let result_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let badges: Vec<String> = (0..4)
        .map(|index| driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string())
        .collect();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let count_all = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let copy_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let requests_after_double_send = stub.request_count();
    shot("ai-13-day-close-result");
    check(
        "the manual result frame shows the four sections with badges, citations and Copy standup after one Send",
        result_sentence == format!("Drafted the close for {today}.")
            && badges == vec!["Moved", "Blocked", "Decisions", "Tomorrow"]
            && first_citation == format!("[[{today}]]")
            && count_all == "4 of 4 selected"
            && copy_label == "Copy standup"
            && requests_after_double_send == 1,
        format!(
            "sentence={result_sentence:?} badges={badges:?} citation={first_citation:?} count={count_all:?} copy={copy_label:?} requests={requests_after_double_send}"
        ),
    );

    // Uncheck the first (Moved) line: partial notice appears.
    driver::press_key(key::SPACE, modifier::NONE);
    driver::settle();
    let count_partial = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    check(
        "unchecking a line warns that the close will be partial",
        count_partial == "3 of 4 selected"
            && notice == lognotes_core::ai::day_close::PARTIAL_NOTICE,
        format!("count={count_partial:?} notice={notice:?}"),
    );

    // Copy standup from the sheet: local, checked subset, deduped, generated excluded.
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiStatus")));
    let status_text = driver::named_text(&QString::from("aiStatus"), 0).to_string();
    let copied_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let clipboard = driver::clipboard_text().to_string();
    let expected_status =
        format!("Copied standup for the morning of {tomorrow} (day closed: {today}).");
    let requests_after_copy = stub.request_count();
    shot("ai-14-day-close-standup");
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    check(
        "Copy standup from the sheet copies the checked subset, dedupes the agenda and makes no request",
        status_text == expected_status
            && copied_label == "Copied"
            && copy_reset == "Copy standup"
            && clipboard.starts_with("Yesterday: none\nToday: ")
            && clipboard.contains("Review the archive PR")
            && clipboard.contains("File the expense report")
            && clipboard.contains("\nBlockers: Waiting on infra")
            && clipboard.matches("Review the archive PR").count() == 1
            && !clipboard.contains("Generated agenda secret")
            && requests_after_copy == 0,
        format!(
            "status={status_text:?} expected={expected_status:?} label={copied_label:?} reset={copy_reset:?} clipboard={clipboard:?} requests={requests_after_copy}"
        ),
    );

    // Accept the subset: one undo step, partial close recorded, heading Closed/Close again.
    let day_blocks_before_accept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.journal_page(&today).expect("journal").expect("page");
        store
            .page_blocks_all(page.id)
            .expect("blocks")
            .into_iter()
            .map(|block| {
                (
                    block.id,
                    block.parent_id,
                    block.content,
                    block.marker,
                    block.scheduled_date,
                )
            })
            .collect::<Vec<_>>()
    };
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::named_text(&QString::from("dayCloseButton"), 0).to_string() == "Close again"
    });
    let closed_chip = driver::visible(&QString::from("dayCloseChip"));
    let closed_label = driver::named_text(&QString::from("dayCloseChipLabel"), 0).to_string();
    let closed_name =
        driver::accessible(&QString::from("dayCloseButton"), 0, &QString::from("name")).to_string();
    let focus_after_accept = driver::focus_name().to_string();
    let (roots_after_accept, section_labels, items, accepted_row) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .journal_page(&today)
            .expect("journal read")
            .expect("page exists");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let roots = lognotes_core::ai::day_close::close_roots(&store, &today).expect("roots");
        let root = roots.first().copied().unwrap_or(-1);
        let sections: Vec<String> = blocks
            .iter()
            .filter(|b| b.parent_id == Some(root))
            .map(|b| b.content.clone())
            .collect();
        let section_ids: std::collections::HashSet<i64> = blocks
            .iter()
            .filter(|b| b.parent_id == Some(root))
            .map(|b| b.id)
            .collect();
        let items: Vec<(String, String)> = blocks
            .iter()
            .filter(|b| {
                b.parent_id
                    .is_some_and(|parent| section_ids.contains(&parent))
            })
            .map(|b| {
                (
                    b.content.clone(),
                    b.marker.map(Marker::label).unwrap_or("").to_string(),
                )
            })
            .collect();
        let rows = store.ai_run_log().expect("run log");
        let accepted = rows
            .iter()
            .rev()
            .find(|row| {
                row.feature == "day_close" && row.period == today && row.accepted_at.is_some()
            })
            .cloned();
        (roots, sections, items, accepted)
    };
    let mut waited = 0;
    while focus_after_accept != "blockEditor" && waited < 40 {
        driver::wait_ms(100);
        waited += 1;
        if driver::focus_name().to_string() == "blockEditor" {
            break;
        }
    }
    let focus_after_accept = driver::focus_name().to_string();
    let accepted_row = accepted_row.expect("accepted run row");
    let partial_stored = roots_after_accept.len() == 1
        && section_labels == vec!["Blocked", "Decisions", "Tomorrow"]
        && items.iter().all(|(_, marker)| marker.is_empty())
        && items
            .iter()
            .any(|(text, _)| text == &format!("Waiting on infra [[{today}]]"))
        && items
            .iter()
            .any(|(text, _)| text == "Review the archive PR [[Day Close Planning]]")
        && accepted_row.complete == Some(false)
        && accepted_row.source_hash.is_some()
        && accepted_row.output_hash.is_some()
        && accepted_row.billed
        && accepted_row.outcome == lognotes_core::RunOutcome::Success;
    shot("ai-15-day-close-written");
    check(
        "Accept writes the checked subset, records a partial close, and returns focus to the opener",
        closed_chip
            && closed_label == "Closed"
            && closed_name == format!("Close the day again for {}", long_date_label(&today))
            && focus_after_accept == "blockEditor"
            && partial_stored,
        format!(
            "chip={closed_chip} label={closed_label:?} name={closed_name:?} focus={focus_after_accept:?} roots={roots_after_accept:?} sections={section_labels:?} items={items:?} accepted={accepted_row:?}"
        ),
    );

    // One undo removes the close root; redo restores it; human block untouched.
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
            .is_some_and(|roots| roots.is_empty())
    });
    driver::settle();
    let undone_button = driver::named_text(&QString::from("dayCloseButton"), 0).to_string();
    let blocks_after_undo = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            Some(
                store
                    .page_blocks_all(page.id)
                    .ok()?
                    .into_iter()
                    .map(|block| {
                        (
                            block.id,
                            block.parent_id,
                            block.content,
                            block.marker,
                            block.scheduled_date,
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap_or_default();
    let human_identical = blocks_after_undo == day_blocks_before_accept;
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    check(
        "one undo removes the accepted close, redo restores it, and the human blocks are byte-identical",
        undone_button == "Close the day" && human_identical,
        format!("button={undone_button:?} identical={human_identical}"),
    );

    // ---- hand-edited close warning and the two-step replace confirmation -------------------
    let close_line_id = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.journal_page(&today).expect("journal").expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        blocks
            .into_iter()
            .find(|b| b.content.starts_with("Waiting on infra"))
            .map(|b| b.id)
    };
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let line = close_line_id.expect("close line");
        store
            .update_content(
                line,
                &format!("Waiting on infra (edited by hand) [[{today}]]"),
            )
            .expect("hand edit");
    }
    let second_reply = format!(
        r#"{{"moved":[{{"text":"Replacement moved line","citations":["{first_source}"]}}],"blocked":[],"decisions":[],"tomorrow":[]}}"#
    );
    stub.push(&second_reply);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_warning = format!(
        "The existing close on {today} was edited by hand; replacing it loses those edits."
    );
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let roots_before_enter = lognotes_core::ai::day_close::close_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &today,
    )
    .expect("roots");
    // Two rapid Enters must not bypass the warning: the first only enters the confirm state,
    // moves focus to Cancel, and the second cancels the confirm rather than replacing.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let still_after_enter = driver::visible(&QString::from("aiTreeList"));
    let enter_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let roots_after_enter = lognotes_core::ai::day_close::close_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &today,
    )
    .expect("roots");
    let new_line_after_enter = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|b| b.content.starts_with("Replacement moved line")),
            )
        })
        .unwrap_or(false);
    let repeated_enter_safe = still_after_enter
        && enter_label == "Accept"
        && roots_after_enter == roots_before_enter
        && !new_line_after_enter;
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let replace_focus = driver::focus_name().to_string();
    let replace_extra_hidden = !driver::visible(&QString::from("aiExtraAction"));
    let cancel_label = driver::named_text(&QString::from("aiCancel"), 0).to_string();
    let still_open = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiAccept")));
    let back_to_result = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept"
        && driver::visible(&QString::from("aiExtraAction"));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Replace the close"
    });
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, &today).ok())
        .unwrap_or_default();
    let replaced_has_new = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.journal_page(&today).ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|b| b.content.starts_with("Replacement moved line")),
            )
        })
        .unwrap_or(false);
    let _ = stub.request_count();
    shot("ai-16-day-close-replace");
    check(
        "a hand-edited close warns and needs the Replace the close confirmation",
        warning == expected_warning
            && repeated_enter_safe
            && still_open
            && replace_label == "Replace the close"
            && replace_focus == "aiCancel"
            && cancel_label == "Cancel"
            && replace_extra_hidden
            && back_to_result
            && replaced_roots.len() == 1
            && replaced_has_new,
        format!(
            "warning={warning:?} expected={expected_warning:?} repeated_enter={repeated_enter_safe} open={still_open} label={replace_label:?} focus={replace_focus:?} cancel={cancel_label:?} extra_hidden={replace_extra_hidden} back={back_to_result} roots={replaced_roots:?} new={replaced_has_new}"
        ),
    );

    let read_page = |name: &str| -> Vec<lognotes_core::BlockRow> {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store.page_by_name(name).ok().flatten()?;
                store.page_blocks_all(page.id).ok()
            })
            .unwrap_or_default()
    };

    // ---- named pages never offer /close and never rewrite the typed token ------------------
    let named_page = "Close Named Page";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_page(named_page).expect("named page");
        store
            .insert_block(page, None, "named page block")
            .expect("named block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(named_page));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == named_page);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/"));
    driver::settle();
    wait_until(|| driver::visible(&QString::from("slashMenu")));
    let named_slash_has_close = slash_menu_offers_close();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::press_key(0x0100_0003, modifier::NONE);
    driver::settle();
    let named_after_slash = read_page(named_page);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let named_close_menu = driver::visible(&QString::from("slashMenu"));
    let named_close_offered = slash_menu_offers_close();
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    let named_after_close = read_page(named_page);
    check(
        "named pages neither offer Close the day nor strip /close from the block",
        !named_slash_has_close
            && named_after_slash.len() == 1
            && named_after_slash[0].content == "named page block"
            && !named_close_menu
            && !named_close_offered
            && named_after_close.len() == 1
            && named_after_close[0].content == "named page block",
        format!(
            "slash_close={named_slash_has_close} after_slash={:?} menu={named_close_menu} offered={named_close_offered} after_close={:?}",
            named_after_slash
                .iter()
                .map(|b| b.content.as_str())
                .collect::<Vec<_>>(),
            named_after_close
                .iter()
                .map(|b| b.content.as_str())
                .collect::<Vec<_>>()
        ),
    );

    // ---- provider failures leave the day unchanged; malformed raw is copyable ---------------
    let failure_day = "2020-02-01";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(failure_day).expect("failure day");
        store
            .insert_block(page, None, "failure source")
            .expect("failure block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(failure_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == failure_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push_http(401, r#"{"error":"bad key"}"#);
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let unauthorized_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let unauthorized_copy_hidden = !driver::visible(&QString::from("aiCopy"));
    let unauthorized_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    stub.push("not json");
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let malformed_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let malformed_raw = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let malformed_clipboard = driver::clipboard_text().to_string();
    let malformed_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    stub.push_close();
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let network_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let network_requests = stub.request_count();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let failure_rows = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let rows = store.ai_run_log().ok()?;
            Some(
                rows.iter()
                    .filter(|row| {
                        row.feature == "day_close"
                            && row.period == failure_day
                            && row.outcome == lognotes_core::RunOutcome::Failure
                            && row.billed
                            && row.accepted_at.is_none()
                            && row.source_hash.is_some()
                    })
                    .count(),
            )
        })
        .unwrap_or(0);
    check(
        "401, malformed and dropped replies leave the day unchanged and log one failure row each",
        unauthorized_text == "the model refused the credentials (401): bad key"
            && unauthorized_copy_hidden
            && unauthorized_requests == 1
            && malformed_text.contains("something unreadable")
            && malformed_raw == "not json"
            && malformed_clipboard == "not json"
            && malformed_requests == 1
            && network_text.starts_with("could not reach the model")
            && network_requests == 1
            && failure_rows == 3,
        format!(
            "unauthorized={unauthorized_text:?} copy_hidden={unauthorized_copy_hidden} req={unauthorized_requests} malformed={malformed_text:?} raw={malformed_raw:?} clipboard={malformed_clipboard:?} malformed_req={malformed_requests} network={network_text:?} network_req={network_requests} failures={failure_rows}"
        ),
    );

    // ---- non-empty reply with no citable lines is empty with billed = true -----------------
    let quiet_day = "2020-02-02";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(quiet_day).expect("quiet day");
        store
            .insert_block(page, None, "quiet source")
            .expect("quiet block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from(quiet_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == quiet_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push(r#"{"moved":[{"text":"Ghost","citations":["b99"]}],"blocked":[],"decisions":[],"tomorrow":[]}"#);
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiSentence"), 0)
            .to_string()
            .starts_with("Nothing to close on 2020-02-02")
    });
    let quiet_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let quiet_no_body = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiAccept"))
        && driver::visible(&QString::from("aiResultClose"));
    let quiet_requests = stub.request_count();
    let quiet_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.feature == "day_close" && row.period == quiet_day)
        });
    let quiet_run = quiet_row.as_ref().is_some_and(|row| {
        row.outcome == lognotes_core::RunOutcome::Empty
            && row.billed
            && row.source_hash.is_some()
            && row.accepted_at.is_none()
    });
    driver::click_named(&QString::from("aiResultClose"), 0);
    driver::settle();
    check(
        "a non-empty reply with no citable lines is empty and billed without writing",
        quiet_sentence
            == "Nothing to close on 2020-02-02: none of the drafted lines could be kept."
            && quiet_no_body
            && quiet_requests == 1
            && quiet_run
            && lognotes_core::ai::day_close::close_roots(
                &Store::open(root.join("lognotes.db")).expect("open store"),
                quiet_day,
            )
            .expect("roots")
            .is_empty(),
        format!(
            "sentence={quiet_sentence:?} no_body={quiet_no_body} req={quiet_requests} row={quiet_row:?}"
        ),
    );

    // ---- section off and standup off: partial acceptance and no Copy standup ---------------
    let section_day = "2020-02-03";
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(section_day).expect("section day");
        store
            .insert_block(page, None, "section source")
            .expect("section block");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.decisions","false"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","false"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                let decisions_off = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("decisions")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                });
                let standup_off = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                });
                decisions_off && standup_off
            })
    });
    driver::call_journal(&QString::from("open_page"), &QString::from(section_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == section_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    stub.push(
        r#"{"moved":[{"text":"Section moved","citations":["b1"]}],"blocked":[{"text":"Section blocked","citations":["b1"]}],"decisions":[{"text":"Section decision","citations":["b1"]}],"tomorrow":[]}"#,
    );
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiNoticeText")));
    let section_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let section_no_copy = !driver::visible(&QString::from("aiExtraAction"));
    let section_requests = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, section_day).ok())
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    let section_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, section_day).ok())
        .unwrap_or_default();
    let section_blocks = read_page(section_day);
    let section_root = section_roots.first().copied();
    let section_labels: Vec<String> = section_blocks
        .iter()
        .filter(|block| block.parent_id == section_root)
        .map(|block| block.content.clone())
        .collect();
    let section_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "day_close" && row.period == section_day && row.accepted_at.is_some()
            })
        });
    let section_accepted = section_row.as_ref().is_some_and(|row| {
        row.complete == Some(false)
            && row.source_hash.is_some()
            && row.output_hash.is_some()
            && row.accepted_at.is_some()
            && row.outcome == lognotes_core::RunOutcome::Success
    });
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.decisions","true"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.day_close.standup","true"]"#),
    );
    wait_until(|| {
        ai_feature("day_close")
            .get("settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                let decisions_on = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("decisions")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                });
                let standup_on = settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("standup")
                        && setting.get("value").and_then(Value::as_bool) == Some(true)
                });
                decisions_on && standup_on
            })
    });
    check(
        "a section-off accept records complete=false, warns partial, and standup-off hides Copy standup",
        section_notice == lognotes_core::ai::day_close::PARTIAL_NOTICE
            && section_no_copy
            && section_requests == 1
            && section_roots.len() == 1
            && section_labels == vec!["Moved".to_string(), "Blocked".to_string()]
            && section_accepted,
        format!(
            "notice={section_notice:?} no_copy={section_no_copy} req={section_requests} roots={section_roots:?} sections={section_labels:?} row={section_row:?}"
        ),
    );
    let _ = stub.request_count();

    // ---- empty day, over budget and duplicate roots ---------------------------------------
    let empty_day = "2020-01-01";
    driver::call_journal(&QString::from("open_page"), &QString::from(empty_day));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == empty_day);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiSentence"), 0)
            .to_string()
            .starts_with("Nothing to close on 2020-01-01")
    });
    let empty_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let empty_no_body = !driver::visible(&QString::from("aiTreeList"));
    let empty_close_only = driver::visible(&QString::from("aiResultClose"));
    let empty_requests = stub.request_count();
    driver::click_named(&QString::from("aiResultClose"), 0);
    driver::settle();
    wait_until(|| driver::focus_name().to_string() == "dayCloseButton");
    let empty_focus = driver::focus_name().to_string();
    let empty_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.period == empty_day)
        });
    let empty_run = empty_row.as_ref().is_some_and(|row| {
        row.outcome == lognotes_core::RunOutcome::Empty
            && !row.billed
            && row.source_hash.is_some()
            && row.schedule_period.as_deref() == Some(empty_day)
    });
    // Over-budget day: seed a block over 24 KiB.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let over = store
            .ensure_journal_page("2020-01-02")
            .expect("over budget day");
        store
            .insert_block(over, None, &"x".repeat(25 * 1024))
            .expect("large block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("2020-01-02"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "2020-01-02"
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_no_body = !driver::visible(&QString::from("aiTreeList"));
    let budget_requests = stub.request_count();
    let budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.period == "2020-01-02")
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.accepted_at.is_none()
        });
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    // Duplicate close roots refuse before a provider call.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let day = store
            .ensure_journal_page("2020-01-03")
            .expect("duplicate day");
        store.insert_block(day, None, "human").expect("human");
        store
            .insert_block(day, None, "[ai] Day close")
            .expect("first close");
        store
            .insert_block(day, None, "[ai] Day close")
            .expect("second close");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("2020-01-03"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "2020-01-03"
    });
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("dayCloseButton")));
    driver::click_named(&QString::from("dayCloseButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let duplicate_requests = stub.request_count();
    let duplicate_roots = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| lognotes_core::ai::day_close::close_roots(&store, "2020-01-03").ok())
        .unwrap_or_default()
        .len();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| row.feature == "day_close" && row.period == "2020-01-03")
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.accepted_at.is_none()
        });
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    shot("ai-17-day-close-refusals");
    check(
        "empty, over-budget and duplicate-root days resolve locally with the fixed sentences and no request",
        empty_sentence == "Nothing to close on 2020-01-01: no blocks and no scheduled tasks."
            && empty_no_body
            && empty_close_only
            && empty_requests == 0
            && empty_focus == "dayCloseButton"
            && empty_run
            && budget_text.contains("2020-01-02 is ")
            && budget_text.contains("of blocks")
            && budget_text.contains("over the 24 KiB budget; nothing was sent")
            && budget_text.contains("Raise “Input budget” under Day close in Settings › AI")
            && budget_no_body
            && budget_requests == 0
            && budget_refused
            && duplicate_text
                == "This day has more than one [ai] Day close. Delete the extra ones, then close the day again; nothing was written."
            && duplicate_requests == 0
            && duplicate_roots == 2
            && duplicate_refused,
        format!(
            "empty={empty_sentence:?} no_body={empty_no_body} close_only={empty_close_only} req={empty_requests} focus={empty_focus:?} run={empty_run} budget={budget_text:?} budget_no_body={budget_no_body} budget_req={budget_requests} refused={budget_refused} dup={duplicate_text:?} dup_req={duplicate_requests} roots={duplicate_roots} dup_refused={duplicate_refused}"
        ),
    );

    // Turn Day close off at the end: the entry points disappear.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 500.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_day_close"), 0);
    wait_until(|| {
        ai_feature("day_close")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == today
            && driver::row_count() > 1
    });
    driver::settle();
    let final_button_hidden = !driver::visible(&QString::from("dayCloseButton"))
        && !driver::visible(&QString::from("dayCloseChip"));
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    let final_help_hidden = !shortcuts_has_close_line();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from("/close"));
    driver::settle();
    let final_slash_hidden =
        !driver::visible(&QString::from("slashMenu")) && !slash_menu_offers_close();
    for _ in 0..6 {
        driver::press_key(0x0100_0003, modifier::NONE);
    }
    driver::settle();
    check(
        "turning Day close off removes the button, chip, slash entry and help line",
        final_button_hidden && final_help_hidden && final_slash_hidden,
        format!(
            "button_hidden={final_button_hidden} help_hidden={final_help_hidden} slash_hidden={final_slash_hidden}"
        ),
    );

    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

pub(super) fn long_date_label(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date");
    let weekday = match parsed.weekday() {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    };
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!(
        "{weekday}, {} {}, {}",
        months[(parsed.month() - 1) as usize],
        parsed.day(),
        parsed.year()
    )
}

pub(super) fn short_date_label(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a date");
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {}",
        parsed.day(),
        months[(parsed.month() - 1) as usize],
        parsed.year()
    )
}

pub(super) fn run_weekly_review(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.weekly-saved");
    let hidden_config = root.join("lognotes-ai.json.weekly-hidden");
    let _ = std::fs::remove_file(&hidden_config);
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "weekly-model", true);
    let today_date = chrono::Local::now().date_naive();
    let today = today_date.format("%Y-%m-%d").to_string();
    let current_week = lognotes_core::ai::weekly_review::current_week(today_date);
    let last_week = lognotes_core::ai::weekly_review::last_complete_week(today_date);
    let week_label = current_week.label.clone();
    let host = format!("127.0.0.1:{}", stub.port);
    let stale_announce_count = || {
        driver::named_string(
            &QString::from("mainWindow"),
            &QString::from("weeklyStaleAnnounceCount"),
        )
        .to_string()
        .parse::<u32>()
        .unwrap_or(0)
    };

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }

    // Open Settings so the new provider file is read; Weekly review starts off.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    if ai_feature("weekly_review")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
    {
        driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
        wait_until(|| {
            ai_feature("weekly_review")
                .get("enabled")
                .and_then(Value::as_bool)
                == Some(false)
        });
    }
    let subview_off_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));

    // ---- schema copy, controls and persistence -------------------------------------------
    let feature = ai_feature("weekly_review");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let settings_shape_ok = feature.get("title").and_then(Value::as_str) == Some("Weekly review")
        && feature.get("blurb").and_then(Value::as_str)
            == Some(
                "Reviews a week of journal days by project: what moved, achievements, recurring blockers, open commitments and next week.",
            )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the week's journal days (or their complete day closes), open agenda rows due by the week's Sunday, and up to 300 page names.",
            )
        && feature.get("default_model_hint").and_then(Value::as_str)
            == Some("This is the feature that benefits from a stronger model.")
        && setting("schedule").get("value")
            == Some(&json!({"mode": "manual", "day": "fri", "time": "17:00"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.")
        && setting("week").get("label").and_then(Value::as_str) == Some("Week")
        && setting("week").get("value") == Some(&json!("current"))
        && setting("week").get("description").and_then(Value::as_str)
            == Some(
                "Which week a manual review reads. On a Monday with nothing written yet this week, the sheet starts on Last complete week; you can change it before sending. With Confirm before sending off the run uses this setting.",
            )
        && setting("budget_kib").get("label").and_then(Value::as_str) == Some("Input budget")
        && setting("budget_kib").get("unit").and_then(Value::as_str) == Some("KiB")
        && setting("budget_kib").get("value") == Some(&json!(64))
        && setting("budget_kib").get("min").and_then(Value::as_f64) == Some(16.0)
        && setting("budget_kib").get("max").and_then(Value::as_f64) == Some(256.0)
        && setting("budget_kib").get("step").and_then(Value::as_f64) == Some(8.0)
        && setting("max_pages").get("label").and_then(Value::as_str) == Some("Page names sent")
        && setting("max_pages").get("value") == Some(&json!(300))
        && setting("max_pages").get("min").and_then(Value::as_f64) == Some(10.0)
        && setting("max_pages").get("max").and_then(Value::as_f64) == Some(1000.0)
        && setting("max_pages").get("step").and_then(Value::as_f64) == Some(25.0)
        && setting("progress").get("label").and_then(Value::as_str) == Some("Per-project progress")
        && setting("progress").get("value") == Some(&json!(true))
        && setting("achievements").get("label").and_then(Value::as_str) == Some("Achievements")
        && setting("recurring_blockers")
            .get("label")
            .and_then(Value::as_str)
            == Some("Recurring blockers")
        && setting("open_commitments")
            .get("label")
            .and_then(Value::as_str)
            == Some("Open commitments")
        && setting("next_week").get("label").and_then(Value::as_str) == Some("Next week")
        && setting("draft_button").get("label").and_then(Value::as_str)
            == Some("Manager update draft")
        && setting("draft_button")
            .get("description")
            .and_then(Value::as_str)
            == Some("Offer Draft update in the review sheet.")
        && setting("draft_button").get("value") == Some(&json!(false))
        && setting("draft_tone").get("label").and_then(Value::as_str) == Some("Update tone")
        && setting("draft_tone")
            .get("description")
            .and_then(Value::as_str)
            == Some("Tone of the manager update draft.")
        && setting("draft_tone").get("value") == Some(&json!("plain"))
        && setting("max_items").get("label").and_then(Value::as_str) == Some("Items per section")
        && setting("max_items").get("value") == Some(&json!(7));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_weekly_review"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    let expanded_controls =
        driver::visible(&QString::from("aiSetting_weekly_review_budget_kib_inc"))
            && driver::visible(&QString::from("aiSetting_weekly_review_max_pages_inc"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_week_option_current",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_week_option_last_complete",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_progress_control"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_achievements_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_recurring_blockers_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_open_commitments_control",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_next_week_control"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_draft_button_control",
            ))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_draft_tone_option_formal",
            ))
            && driver::visible(&QString::from("aiSetting_weekly_review_max_items_inc"))
            && driver::visible(&QString::from(
                "aiSetting_weekly_review_schedule_mode_weekly",
            ))
            && driver::visible(&QString::from("aiScheduleTime_weekly_review"));
    check(
        "the Weekly review settings render every schema control with Designer copy and defaults",
        settings_shape_ok
            && expanded_controls
            && subview_off_hidden
            && ai_feature("weekly_review")
                .pointer("/badge_source")
                .and_then(Value::as_str)
                == Some("pending_run"),
        format!(
            "shape={settings_shape_ok} controls={expanded_controls} off_hidden={subview_off_hidden}"
        ),
    );

    // Change and persist the settings through the same validated setting path as the controls.
    for (key, value) in [
        ("ai.feature.weekly_review.draft_button", "true"),
        ("ai.feature.weekly_review.draft_tone", "formal"),
        ("ai.feature.weekly_review.budget_kib", "72"),
        ("ai.feature.weekly_review.max_pages", "325"),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| ai_setting("weekly_review", "draft_button") == json!(true));
    wait_until(|| ai_setting("weekly_review", "draft_tone") == json!("formal"));
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(72));
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(325));
    for (key, value) in [
        ("ai.feature.weekly_review.draft_tone", "plain"),
        ("ai.feature.weekly_review.budget_kib", "64"),
        ("ai.feature.weekly_review.max_pages", "300"),
        ("ai.feature.weekly_review.schedule.mode", "weekly"),
        ("ai.feature.weekly_review.schedule.day", "fri"),
        ("ai.feature.weekly_review.schedule.time", "17:00"),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| ai_setting("weekly_review", "draft_tone") == json!("plain"));
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(300));
    let weekly_summary = "Runs weekly on Friday at 17:00 and sends without asking.";
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some(weekly_summary)
    });
    let got_weekly_summary = ai_feature("weekly_review")
        .pointer("/schedule/summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some("Runs only when you start it.")
    });
    // Enable Weekly review; the sub-view button appears and opens the sheet.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_button = driver::visible(&QString::from("aiWeeklyReviewButton"));
    let subview_name = driver::accessible(
        &QString::from("aiWeeklyReviewButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let subview_desc = driver::accessible(
        &QString::from("aiWeeklyReviewButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    driver::click_named(&QString::from("aiWeeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let subview_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiWeeklyReviewButton");
    let subview_focus_back = driver::focus_name().to_string();

    // Persist across reopening the sub-view.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSettings_weekly_review"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiSetting_weekly_review_budget_kib_inc")));
    let settings_persisted = ai_setting("weekly_review", "budget_kib") == json!(64)
        && ai_setting("weekly_review", "max_pages") == json!(300)
        && ai_setting("weekly_review", "draft_button") == json!(true)
        && ai_setting("weekly_review", "draft_tone") == json!("plain");
    shot("ai-19-weekly-settings");
    check(
        "the sub-view Weekly review button opens the sheet, returns focus and settings persist",
        subview_button
            && subview_name == "Weekly review"
            && subview_desc == "With AI. Reviews a week of your journal in a sheet."
            && subview_title == format!("Weekly review · {week_label}")
            && subview_focus_back == "aiWeeklyReviewButton"
            && settings_persisted
            && got_weekly_summary == "Runs weekly on Friday at 17:00 and sends without asking.",
        format!(
            "button={subview_button} name={subview_name:?} desc={subview_desc:?} title={subview_title:?} focus={subview_focus_back:?} persisted={settings_persisted} summary={got_weekly_summary:?}"
        ),
    );
    // Master off and a missing provider hide the sub-view Weekly review button, then restore it.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let subview_master_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_master_restored = driver::visible(&QString::from("aiWeeklyReviewButton"));
    std::fs::rename(&config_path, &hidden_config).expect("hide weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let subview_provider_hidden = !driver::visible(&QString::from("aiWeeklyReviewButton"));
    std::fs::rename(&hidden_config, &config_path).expect("restore weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("aiWeeklyReviewButton")));
    let subview_provider_restored = driver::visible(&QString::from("aiWeeklyReviewButton"));
    check(
        "master off and a missing provider hide the sub-view Weekly review button, then restore it",
        subview_master_hidden
            && subview_master_restored
            && subview_provider_hidden
            && subview_provider_restored,
        format!(
            "master_hidden={subview_master_hidden} master_restored={subview_master_restored} provider_hidden={subview_provider_hidden} provider_restored={subview_provider_restored}"
        ),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();

    // ---- seed the current week, a project, an agenda row ---------------------------------
    let (project_source, agenda_source) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open seed store");
        let project = store.ensure_page("Weekly Project").expect("project page");
        let ops = store.ensure_page("Weekly Ops").expect("ops page");
        let journal = store.ensure_journal_page(&today).expect("today page");
        store
            .insert_block(journal, None, "Weekly shipped card view [[Weekly Project]]")
            .expect("seed project block");
        let task = store
            .insert_block(ops, None, "Weekly open task")
            .expect("seed task");
        store
            .set_scheduled(task, Some(&today))
            .expect("schedule task");
        let last_day = store
            .ensure_journal_page(&last_week.start_string())
            .expect("last week day");
        store
            .insert_block(last_day, None, "Weekly last week seed [[Weekly Project]]")
            .expect("seed last week block");
        let _ = project;
        let scope = weekly_scope_for(root, &current_week, today_date);
        let project_source = scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content.contains("Weekly shipped card view"))
            .map(|block| block.source_id)
            .expect("project source id");
        let agenda_source = scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content == "Weekly open task")
            .map(|block| block.source_id)
            .expect("agenda source id");
        (project_source, agenda_source)
    };
    let scope_current = weekly_scope_for(root, &current_week, today_date);
    assert!(
        scope_current
            .page_names
            .iter()
            .any(|name| name == "Weekly Project"),
        "linked project page is sent as a known page name: {:?}",
        scope_current.page_names
    );
    let expected_confirm = scope_current.confirm_line(&host, "weekly-model");
    let expected_success = scope_current.success_sentence();
    let date_dest = today.clone();

    // ---- journal row availability and confirm before sending ------------------------------
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_button = driver::visible(&QString::from("weeklyReviewButton"));
    let journal_name = driver::accessible(
        &QString::from("weeklyReviewButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let journal_desc = driver::accessible(
        &QString::from("weeklyReviewButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    // Master off and a missing provider hide the journal Weekly review button, then restore it.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","false"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(false));
    driver::settle();
    let journal_master_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.enabled","true"]"#),
    );
    wait_until(|| ai_state().get("enabled").and_then(Value::as_bool) == Some(true));
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_master_restored = driver::visible(&QString::from("weeklyReviewButton"));
    std::fs::rename(&config_path, &hidden_config).expect("hide weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("missing")
    });
    driver::settle();
    let journal_provider_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    std::fs::rename(&hidden_config, &config_path).expect("restore weekly provider config");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    wait_until(|| driver::visible(&QString::from("weeklyReviewButton")));
    let journal_provider_restored = driver::visible(&QString::from("weeklyReviewButton"));
    check(
        "master off and a missing provider hide the journal Weekly review button, then restore it",
        journal_master_hidden
            && journal_master_restored
            && journal_provider_hidden
            && journal_provider_restored,
        format!(
            "master_hidden={journal_master_hidden} master_restored={journal_master_restored} provider_hidden={journal_provider_hidden} provider_restored={journal_provider_restored}"
        ),
    );
    let rows_before = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    let sheet_json: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let confirm_title = sheet_json
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let confirm_week = sheet_json
        .get("week_choice")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let week_row_visible = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let confirm_clean = !driver::journal_property(&QString::from("ai_state"))
        .to_string()
        .contains("livetest-secret")
        && !confirm_line.contains("livetest-secret");
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("run log")
        .len();
    let requests_after_cancel = stub.request_count();
    let journal_focus_back = driver::focus_name().to_string();
    shot("ai-20-weekly-confirm");
    check(
        "the journal Weekly review button opens the confirm with week choice, exact scope line and Cancel writes nothing",
        journal_button
            && journal_name == "Weekly review"
            && journal_desc == "With AI. Reviews a week of your journal in a sheet."
            && confirm_title == format!("Weekly review · {week_label}")
            && confirm_week == "current"
            && week_row_visible
            && confirm_line == expected_confirm
            && confirm_focus == "aiConfirmCancel"
            && confirm_clean
            && rows_before == rows_after_cancel
            && requests_after_cancel == 0
            && journal_focus_back == "weeklyReviewButton",
        format!(
            "button={journal_button} name={journal_name:?} desc={journal_desc:?} title={confirm_title:?} week={confirm_week:?} row={week_row_visible} line={confirm_line:?} expected={expected_confirm:?} focus={confirm_focus:?} clean={confirm_clean} rows={rows_before}/{rows_after_cancel} req={requests_after_cancel} back={journal_focus_back:?}"
        ),
    );

    // Week switching re-assembles the scope and updates the confirm line; the setting is unchanged.
    let scope_last = weekly_scope_for(root, &last_week, today_date);
    let expected_last_confirm = scope_last.confirm_line(&host, "weekly-model");
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_last_confirm
    });
    let switched_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let setting_unchanged = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        store
            .setting("ai.feature.weekly_review.week")
            .expect("setting read")
            .is_none_or(|value| value == "current")
    };
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    check(
        "switching This week / Last complete week updates the confirm line without writing the setting",
        switched_line == expected_last_confirm && setting_unchanged,
        format!(
            "line={switched_line:?} expected={expected_last_confirm:?} setting={setting_unchanged}"
        ),
    );

    // A root with no recorded accepted hash warns and requires Replace the review.
    let (no_hash_page, no_hash_root) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open no-hash store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("weekly page");
        let root_id = store
            .insert_block(
                page,
                None,
                &lognotes_core::ai::weekly_review::root_text(&week_label),
            )
            .expect("no-hash root");
        (page, root_id)
    };
    let _ = stub.request_count();
    let no_hash_reply = json!({
        "achievements": [
            {"text": "Previously reviewed line", "citations": [project_source.clone()]}
        ]
    })
    .to_string();
    stub.push(&no_hash_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_hash_warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_no_hash =
        lognotes_core::ai::weekly_review::WeeklyReplaceWarning::UnknownHash.sentence(&week_label);
    let no_hash_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let no_hash_replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let no_hash_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let no_hash_still_open = driver::visible(&QString::from("aiTreeList"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_hash_back = driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        store
            .delete_block(no_hash_root)
            .expect("remove no-hash root");
        store.delete_page(no_hash_page).expect("remove test page");
    }
    let _ = stub.request_count();
    check(
        "a root with no recorded hash warns in the sheet and needs the explicit replace confirmation",
        no_hash_warning == expected_no_hash
            && no_hash_replace_label == "Replace the review"
            && no_hash_roots_before == no_hash_roots_after
            && no_hash_still_open
            && no_hash_back,
        format!(
            "warning={no_hash_warning:?} expected={expected_no_hash:?} label={no_hash_replace_label:?} same={} open={no_hash_still_open} back={no_hash_back}",
            no_hash_roots_before == no_hash_roots_after
        ),
    );

    // ---- send, result tree, partial notice, draft flow, accept subset, undo --------------
    let reply = json!({
        "projects": [
            {"name": "Weekly Project",
             "progress": [{"text": "Shipped card view", "citations": [project_source]}],
             "blocked": [{"text": "Wait on review", "citations": [project_source]}]},
            {"name": "Weekly Ops",
             "progress": [{"text": "Opened task", "citations": [agenda_source]}],
             "blocked": []}
        ],
        "achievements": [{"text": "Weekly win", "citations": [project_source]}],
        "recurring_blockers": [{"text": "Weekly recurring", "citations": [project_source]}],
        "open_commitments": [{"text": "Weekly commitment", "citations": [project_source]}],
        "next_week": [{"text": "Weekly next", "citations": [agenda_source]}]
    })
    .to_string();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    stub.push(&reply);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        matches!(
            driver::focus_name().to_string().as_str(),
            "aiTreeList" | "aiTreeRow"
        )
    });
    let result_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let badges: Vec<String> = (0..9)
        .map(|index| driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string())
        .collect();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let agenda_citation = driver::named_text(&QString::from("aiTreeCitations"), 2).to_string();
    let count_all = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let draft_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    let requests_after_send = stub.request_count();
    shot("ai-21-weekly-result");
    check(
        "the manual result shows project tree lines in fixed order with badges, citations and footer actions",
        result_sentence == expected_success
            && badges
                == vec![
                    "Project",
                    "Progress",
                    "Blocked",
                    "Project",
                    "Progress",
                    "Achievements",
                    "Recurring blockers",
                    "Open commitments",
                    "Next week",
                ]
            && first_citation == format!("[[{date_dest}]]")
            && agenda_citation == "[[Weekly Ops]]"
            && count_all == "9 of 9 selected"
            && draft_label == "Draft update"
            && driver::visible(&QString::from("aiAccept"))
            && driver::visible(&QString::from("aiCancel"))
            && requests_after_send == 1,
        format!(
            "sentence={result_sentence:?} expected={expected_success:?} badges={badges:?} cite1={first_citation:?} cite4={agenda_citation:?} count={count_all:?} draft={draft_label:?} req={requests_after_send}"
        ),
    );

    // Unchecking a line without dropped days shows the unchecked partial notice.
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let partial_unchecked = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let count_unchecked = driver::named_text(&QString::from("aiCount"), 0).to_string();
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let notice_rechecked = !driver::visible(&QString::from("aiNoticeText"));
    check(
        "unchecking a line with no dropped days shows the unchecked-line partial notice",
        partial_unchecked == lognotes_core::ai::weekly_review::PARTIAL_UNCHECKED_NOTICE
            && count_unchecked == "8 of 9 selected"
            && notice_rechecked,
        format!(
            "notice={partial_unchecked:?} count={count_unchecked:?} rechecked={notice_rechecked}"
        ),
    );

    // Draft confirm: Cancel returns to the result without a request or losing checks.
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0)
            .to_string()
            .starts_with("Sending 9 selected review lines")
    });
    let draft_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let expected_draft_confirm =
        lognotes_core::ai::weekly_review::draft_confirm_line(&week_label, 9, &host, "weekly-model");
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let draft_confirm_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let draft_confirm_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    let requests_before_cancel = stub.request_count();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| driver::focus_name().to_string() == "aiExtraAction");
    let draft_cancel_focus = driver::focus_name().to_string();
    let draft_cancel_kept = driver::named_text(&QString::from("aiCount"), 0).to_string()
        == "9 of 9 selected"
        && !driver::visible(&QString::from("weeklyDraftPanel"));
    let requests_after_cancel = stub.request_count();
    check(
        "Draft update confirm names checked lines, week, no journal blocks and host · model; Cancel returns to the result",
        draft_confirm_line == expected_draft_confirm
            && draft_confirm_title == format!("Weekly review · {week_label}")
            && draft_confirm_send == "Send draft"
            && requests_before_cancel == 0
            && requests_after_cancel == 0
            && draft_cancel_focus == "aiExtraAction"
            && draft_cancel_kept,
        format!(
            "line={draft_confirm_line:?} expected={expected_draft_confirm:?} title={draft_confirm_title:?} send={draft_confirm_send:?} focus={draft_cancel_focus:?} kept={draft_cancel_kept}"
        ),
    );

    // Draft call: confirm Send draft -> busy -> panel -> Copy -> stale -> Draft again -> Include.
    let draft_one = "Achievements: Shipped the weekly review\n\nAsks: Review the manager update";
    stub.push(draft_one);
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiBusyText"), 0).to_string() == "Drafting update…"
    });
    wait_until(|| driver::visible(&QString::from("weeklyDraftPanel")));
    let draft_text = driver::named_text(&QString::from("weeklyDraftText"), 0).to_string();
    let draft_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let draft_copy_name =
        driver::accessible(&QString::from("weeklyDraftCopy"), 0, &QString::from("name"))
            .to_string();
    let include_role = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("role"),
    )
    .to_string();
    let include_checked = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let reminder = driver::named_text(&QString::from("weeklyDraftReminder"), 0).to_string();
    let requests_after_draft = stub.request_count();
    driver::click_named(&QString::from("weeklyDraftCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string() == "Copied");
    let copied_label = driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string();
    let clipboard = driver::clipboard_text().to_string();
    driver::wait_ms(2200);
    let copy_reset = driver::named_text(&QString::from("weeklyDraftCopy"), 0).to_string();
    let requests_after_copy = stub.request_count();
    shot("ai-22-weekly-draft");
    check(
        "Draft update shows the draft panel, Copy copies locally and turns Copied for 2 s, Include starts unchecked",
        draft_text == draft_one
            && draft_title == "Manager update · draft"
            && draft_copy_name == "Copy manager update"
            && include_role == "44"
            && include_checked == "false"
            && reminder == "Check names and figures before you paste this anywhere."
            && requests_after_draft == 1
            && copied_label == "Copied"
            && copy_reset == "Copy"
            && clipboard == draft_one
            && requests_after_copy == 0,
        format!(
            "text={draft_text:?} title={draft_title:?} copy_name={draft_copy_name:?} role={include_role} checked={include_checked} reminder={reminder:?} req={requests_after_draft} label={copied_label:?} reset={copy_reset:?} clip={clipboard:?}"
        ),
    );

    // Toggling a line makes the draft stale, clears and disables Include, and keeps Copy.
    let stale_announce_before = stale_announce_count();
    driver::click_named(&QString::from("aiTreeCheckHit"), 5);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
            == "Manager update · draft (out of date)"
    });
    wait_until(|| stale_announce_count() == stale_announce_before + 1);
    let stale_announced_once = stale_announce_count() == stale_announce_before + 1;
    let stale_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let stale_warning = driver::named_text(&QString::from("weeklyDraftStale"), 0).to_string();
    let include_disabled = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("disabled"),
    )
    .to_string()
        == "true";
    let include_cleared = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "false";
    let stale_copy_visible = driver::visible(&QString::from("weeklyDraftCopy"));
    let draft_again_label = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    driver::click_named(&QString::from("aiTreeCheckHit"), 5);
    driver::settle();
    let still_stale = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
        == "Manager update · draft (out of date)";
    check(
        "a checked-line change marks the draft stale, clears and disables Include, and offers Draft again",
        stale_title == "Manager update · draft (out of date)"
            && stale_warning
                == "You changed the selected lines. Draft it again before including it."
            && include_disabled
            && include_cleared
            && stale_copy_visible
            && draft_again_label == "Draft again"
            && still_stale
            && stale_announced_once,
        format!(
            "title={stale_title:?} warning={stale_warning:?} disabled={include_disabled} cleared={include_cleared} copy={stale_copy_visible} action={draft_again_label:?} still={still_stale} announced_once={stale_announced_once} count={}",
            stale_announce_count()
        ),
    );

    // Draft again confirm then Cancel keeps the stale draft without repeating the announcement.
    let _ = stub.request_count();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string()
            == "Manager update · draft (out of date)"
    });
    driver::settle();
    let stale_after_cancel_kept = driver::named_text(&QString::from("weeklyDraftStale"), 0)
        .to_string()
        == "You changed the selected lines. Draft it again before including it."
        && stale_announce_count() == stale_announce_before + 1;
    let stale_cancel_requests = stub.request_count();
    shot("ai-22b-weekly-stale");
    check(
        "the stale warning is announced once and Draft again confirm/Cancel does not repeat it",
        stale_after_cancel_kept && stale_cancel_requests == 0,
        format!(
            "kept={stale_after_cancel_kept} requests={stale_cancel_requests} count={} before={stale_announce_before}",
            stale_announce_count()
        ),
    );

    // Draft call error stays inside the panel; the review, checks and Accept remain usable.
    let _ = stub.request_count();
    stub.push_http(200, "not json");
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("weeklyDraftError")));
    let draft_error_text = driver::named_text(&QString::from("weeklyDraftError"), 0).to_string();
    let draft_error_raw = driver::named_text(&QString::from("weeklyDraftRaw"), 0).to_string();
    let draft_error_tree = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiCount"), 0).to_string() == "9 of 9 selected";
    let draft_error_accept = driver::visible(&QString::from("aiAccept"))
        && driver::accessible(&QString::from("aiAccept"), 0, &QString::from("disabled"))
            .to_string()
            != "true";
    let draft_error_try_again = driver::visible(&QString::from("weeklyDraftRetry"));
    driver::click_named(&QString::from("weeklyDraftRawCopy"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftRawCopy"), 0).to_string() == "Copied"
    });
    let draft_error_clipboard = driver::clipboard_text().to_string();
    let requests_after_draft_error = stub.request_count();
    shot("ai-22c-weekly-draft-error");
    check(
        "a draft-call error shows in the panel with copyable raw reply while the review stays usable",
        draft_error_text.contains("something unreadable")
            && draft_error_raw == "not json"
            && draft_error_clipboard == "not json"
            && draft_error_tree
            && draft_error_accept
            && draft_error_try_again
            && requests_after_draft_error == 1,
        format!(
            "text={draft_error_text:?} raw={draft_error_raw:?} clip={draft_error_clipboard:?} tree={draft_error_tree} accept={draft_error_accept} retry={draft_error_try_again} req={requests_after_draft_error}"
        ),
    );

    // Try again regenerates from the current selection; Include then writes in the same undo.
    let draft_two = "Achievements: Final weekly draft\n\nIn progress: Manager update";
    stub.push(draft_two);
    driver::click_named(&QString::from("weeklyDraftRetry"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("weeklyDraftText"), 0).to_string() == draft_two
    });
    wait_until(|| !driver::visible(&QString::from("weeklyDraftError")));
    let redrafted_title = driver::named_text(&QString::from("weeklyDraftTitle"), 0).to_string();
    let stale_cleared_on_redraft = !driver::visible(&QString::from("weeklyDraftStale"));
    let redrafted_ok = redrafted_title == "Manager update · draft" && stale_cleared_on_redraft;
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyDraftInclude"), 0);
    wait_until(|| {
        driver::accessible(
            &QString::from("weeklyDraftInclude"),
            0,
            &QString::from("checked"),
        )
        .to_string()
            == "true"
    });
    let include_checked_now = driver::accessible(
        &QString::from("weeklyDraftInclude"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "true";
    let requests_before_accept = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let (roots_after_accept, structure_ok, accepted_row) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let root = roots.first().copied().unwrap_or(-1);
        let top: Vec<String> = blocks
            .iter()
            .filter(|block| block.parent_id == Some(root))
            .map(|block| block.content.clone())
            .collect();
        let has_manager = top.contains(&"Manager update".to_string());
        let has_project = top.contains(&"[[Weekly Project]]".to_string());
        let draft_ok = blocks
            .iter()
            .any(|block| block.content == "Achievements: Final weekly draft")
            && blocks
                .iter()
                .any(|block| block.content == "In progress: Manager update");
        let row = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.accepted_at.is_some()
            });
        (roots, has_manager && has_project && draft_ok, row)
    };
    let accepted_row = accepted_row.expect("accepted weekly row");
    let accepted_ok = accepted_row.complete == Some(true)
        && accepted_row.outcome == lognotes_core::RunOutcome::Success
        && accepted_row.billed
        && accepted_row.source_hash.is_some()
        && accepted_row.output_hash.is_some()
        && accepted_row.schedule_period.as_deref() == Some(week_label.as_str())
        && accepted_row.subject_id.is_none();
    shot("ai-23-weekly-written");
    check(
        "Accept with Include writes one root plus Manager update in one step and records complete acceptance",
        roots_after_accept.len() == 1
            && structure_ok
            && include_checked_now
            && redrafted_ok
            && requests_before_accept == 0
            && accepted_ok,
        format!(
            "roots={roots_after_accept:?} structure={structure_ok} include={include_checked_now} redraft={redrafted_ok} req={requests_before_accept} row={accepted_row:?}"
        ),
    );

    // Undo removes the new root and the newly created Weekly review page (draft included).
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()
            })
            .is_none()
    });
    driver::settle();
    let undo_removed_page = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()
        })
        .is_none();
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                lognotes_core::ai::weekly_review::week_roots(&store, &week_label).ok()
            })
            .is_some_and(|roots| roots.len() == 1)
    });
    driver::settle();
    let redo_restored = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks.iter().any(|block| block.content == "Manager update")
                    && blocks
                        .iter()
                        .any(|block| block.content == "Achievements: Final weekly draft"),
            )
        })
        .unwrap_or(false);
    check(
        "one undo removes the review, draft and newly created page; redo restores them",
        undo_removed_page && redo_restored,
        format!("undo={undo_removed_page} redo={redo_restored}"),
    );

    // Human block on the fixed page stays byte-identical across a replacement subset accept.
    let human_text = "  weekly human note\r\nbyte-identical  ";
    let human_id = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        store
            .insert_block(page, None, human_text)
            .expect("human block")
    };
    // Run B: subset acceptance (leave Next week unchecked).
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::click_named(&QString::from("aiTreeCheckHit"), 8);
    driver::settle();
    let subset_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let subset_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let human_ok = blocks
            .iter()
            .find(|block| block.id == human_id)
            .is_some_and(|block| block.content == human_text);
        let root = roots.first().copied().unwrap_or(-1);
        let top: Vec<String> = blocks
            .iter()
            .filter(|block| block.parent_id == Some(root))
            .map(|block| block.content.clone())
            .collect();
        let subset_ok = !top.contains(&"Next week".to_string())
            && !top.contains(&"Manager update".to_string())
            && top.contains(&"[[Weekly Project]]".to_string());
        let row = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.accepted_at.is_some()
            })
            .expect("subset accepted row");
        (
            roots.len() == 1 && human_ok && subset_ok,
            subset_notice == lognotes_core::ai::weekly_review::PARTIAL_UNCHECKED_NOTICE,
            row.complete == Some(false) && row.source_hash.is_some(),
        )
    };
    check(
        "a subset acceptance replaces the root, keeps human blocks byte-identical and records complete=false",
        subset_written.0 && subset_written.1 && subset_written.2,
        format!("written={subset_written:?}"),
    );
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()?;
                let blocks = store.page_blocks_all(page.id).ok()?;
                Some(blocks.iter().any(|block| block.content == "Manager update"))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let undo_restored_draft_and_human = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .find(|block| block.id == human_id)
                    .is_some_and(|block| block.content == human_text)
                    && blocks.iter().any(|block| block.content == "Manager update"),
            )
        })
        .unwrap_or(false);
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                let page = store
                    .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                    .ok()
                    .flatten()?;
                let blocks = store.page_blocks_all(page.id).ok()?;
                Some(!blocks.iter().any(|block| block.content == "Manager update"))
            })
            .unwrap_or(false)
    });
    driver::settle();
    check(
        "undo restores the previous root including its Manager update and keeps the human block byte-identical",
        undo_restored_draft_and_human,
        format!("undo={undo_restored_draft_and_human}"),
    );

    // Hand-edit the current root: warning, two-step Replace the review.
    let edited_line = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let line = blocks
            .into_iter()
            .find(|block| block.content.starts_with("Shipped card view"))
            .expect("line");
        store
            .update_content(line.id, "Shipped card view (edited by hand)")
            .expect("hand edit");
        line.id
    };
    let _ = edited_line;
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let warning = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let expected_warning = format!(
        "The existing review for {week_label} was edited by hand; replacing it loses those edits."
    );
    let roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    // First Accept enters the replace confirmation and writes nothing.
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| driver::focus_name().to_string() == "aiCancel");
    let replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let replace_focus = driver::focus_name().to_string();
    let still_open = driver::visible(&QString::from("aiTreeList"));
    let roots_after_first = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let back_to_result = driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Replace the review"
    });
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots =
            lognotes_core::ai::weekly_review::week_roots(&store, &week_label).expect("roots");
        let page = store
            .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("read")
            .expect("page");
        let blocks = store.page_blocks_all(page.id).expect("blocks");
        let human_ok = blocks
            .iter()
            .find(|block| block.id == human_id)
            .is_some_and(|block| block.content == human_text);
        let new_line = blocks
            .iter()
            .any(|block| block.content.starts_with("Shipped card view [["));
        roots.len() == 1 && human_ok && new_line
    };
    check(
        "a hand-edited root warns; first Accept writes nothing and Esc backs out; Replace the review replaces",
        warning == expected_warning
            && still_open
            && replace_label == "Replace the review"
            && replace_focus == "aiCancel"
            && roots_after_first == roots_before
            && back_to_result
            && replaced,
        format!(
            "warning={warning:?} expected={expected_warning:?} open={still_open} label={replace_label:?} focus={replace_focus:?} same={} back={back_to_result} replaced={replaced}",
            roots_after_first == roots_before
        ),
    );

    // ---- confirm before sending off: the week setting runs without a pre-send sheet ------
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","false"]"#),
    );
    wait_until(|| {
        ai_state()
            .get("confirm_before_send")
            .and_then(Value::as_bool)
            == Some(false)
    });
    let _ = stub.request_count();
    let no_confirm_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiBusyText")));
    let no_confirm_selector = !driver::visible(&QString::from("aiConfirmLine"))
        && !driver::visible(&QString::from("weeklyWeekCurrent"));
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let no_confirm_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let no_confirm_requests = stub.request_count();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let no_confirm_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.confirm_before_send","true"]"#),
    );
    wait_until(|| {
        ai_state()
            .get("confirm_before_send")
            .and_then(Value::as_bool)
            == Some(true)
    });
    check(
        "with confirm before sending off the weekly run uses the week setting without a selector and sends once",
        no_confirm_selector
            && no_confirm_sentence == expected_success
            && no_confirm_requests == 1
            && no_confirm_roots_before == no_confirm_roots_after,
        format!(
            "selector={no_confirm_selector} sentence={no_confirm_sentence:?} req={no_confirm_requests} roots_same={}",
            no_confirm_roots_before == no_confirm_roots_after
        ),
    );

    // Omitted page names appear on the sheet sentence but never in the run-log sentence.
    let extra_page_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        (0..8)
            .map(|index| {
                store
                    .ensure_page(&format!("Weekly page cap {index}"))
                    .expect("extra candidate page")
            })
            .collect::<Vec<_>>()
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.max_pages","10"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(10));
    let capped_scope = weekly_scope_for(root, &current_week, today_date);
    let capped_reply = json!({
        "achievements": [
            {"text": "Capped page names line", "citations": [project_source.clone()]}
        ]
    })
    .to_string();
    let capped_run_before = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_run_log().ok()?.iter().map(|row| row.id).max())
        .unwrap_or(0);
    let _ = stub.request_count();
    stub.push(&capped_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let capped_sheet_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let capped_log_sentence = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().find(|row| {
                row.id > capped_run_before
                    && row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Success
            })
        })
        .map(|row| row.sentence)
        .unwrap_or_default();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in extra_page_ids {
            store.delete_page(id).expect("remove extra candidate page");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.max_pages","300"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "max_pages") == json!(300));
    let _ = stub.request_count();
    check(
        "omitted page names stay on the sheet sentence and are never recorded in the run-log sentence",
        capped_scope.page_names_omitted > 0
            && capped_sheet_sentence == capped_scope.success_sentence()
            && capped_sheet_sentence.contains("omitted")
            && capped_log_sentence == capped_scope.run_log_sentence()
            && !capped_log_sentence.contains("omitted"),
        format!(
            "omitted={} sheet={capped_sheet_sentence:?} expected_sheet={:?} log={capped_log_sentence:?} expected_log={:?}",
            capped_scope.page_names_omitted,
            capped_scope.success_sentence(),
            capped_scope.run_log_sentence()
        ),
    );

    // ---- scheduled run: pending strip, purge modal, missed due week, chooser label -------
    let _ = stub.request_count();
    let schedule_date = today_date + chrono::Duration::days(1);
    let schedule_day_code = match schedule_date.format("%a").to_string().as_str() {
        "Mon" => "mon",
        "Tue" => "tue",
        "Wed" => "wed",
        "Thu" => "thu",
        "Fri" => "fri",
        "Sat" => "sat",
        _ => "sun",
    };
    let now_local = chrono::Local::now();
    let schedule_time = "10:00".to_string();
    let schedule = lognotes_core::ai::ScheduleConfig {
        mode: lognotes_core::ai::ScheduleMode::Weekly,
        day: match schedule_day_code {
            "mon" => lognotes_core::ai::DayOfWeek::Monday,
            "tue" => lognotes_core::ai::DayOfWeek::Tuesday,
            "wed" => lognotes_core::ai::DayOfWeek::Wednesday,
            "thu" => lognotes_core::ai::DayOfWeek::Thursday,
            "fri" => lognotes_core::ai::DayOfWeek::Friday,
            "sat" => lognotes_core::ai::DayOfWeek::Saturday,
            _ => lognotes_core::ai::DayOfWeek::Sunday,
        },
        time: schedule_time.clone(),
    };
    let scheduled_slot = schedule
        .latest_slot_date(now_local.naive_local())
        .expect("weekly due slot");
    let due_week = lognotes_core::ai::weekly_review::WeekRange::from_date(scheduled_slot);
    let due_day = due_week.start_string();
    let due_source = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(&due_day).expect("due day");
        store
            .insert_block(page, None, "Weekly missed week block")
            .expect("due block");
        let scope = weekly_scope_for(root, &due_week, today_date);
        scope
            .citable_blocks()
            .into_iter()
            .find(|block| block.content.contains("Weekly missed week block"))
            .map(|block| block.source_id)
            .expect("due source")
    };
    let due_reply = json!({
        "projects": [],
        "achievements": [{"text": "Reviewed the due week", "citations": [due_source]}],
        "recurring_blockers": [],
        "open_commitments": [],
        "next_week": []
    })
    .to_string();
    for (key, value) in [
        ("ai.feature.weekly_review.schedule.mode", "weekly"),
        ("ai.feature.weekly_review.schedule.day", schedule_day_code),
        (
            "ai.feature.weekly_review.schedule.time",
            schedule_time.as_str(),
        ),
    ] {
        driver::call_host(
            &QString::from("setAiSetting"),
            &QString::from(format!(r#"["{key}","{value}"]"#).as_str()),
        );
    }
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            .is_some_and(|line| line.starts_with("Runs weekly on "))
    });
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    stub.push(&due_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let _ = stub.wait_for_request(std::time::Duration::from_secs(5));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    let pending_entry = ai_state()
        .get("pending_runs")
        .and_then(Value::as_array)
        .and_then(|runs| runs.first())
        .cloned()
        .unwrap_or(Value::Null);
    let pending_label = pending_entry
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expected_pending_label = format!("Weekly review · {}", due_week.label);
    let pending_badge = ai_feature("weekly_review")
        .get("badge_count")
        .and_then(Value::as_u64)
        == Some(1);
    let no_auto_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    wait_until(|| driver::visible(&QString::from("aiPendingStripLabel")));
    let strip_text = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();

    // Turning Weekly review off with the pending sheet shows the purge modal and deletes it.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let kept_after_cancel = ai_feature("weekly_review")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true);
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    let purged_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == due_week.label
                    && row.outcome == lognotes_core::RunOutcome::Purged
            })
        })
        .is_some();
    let purged_hidden = !driver::visible(&QString::from("aiPendingStrip"));
    // Re-enable; the purged slot reopens and prepares the due week's sheet again.
    driver::click_named(&QString::from("aiFeatureSwitch_weekly_review"), 0);
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    driver::close_settings();
    driver::settle();
    stub.push(&due_reply);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    let _ = stub.wait_for_request(std::time::Duration::from_secs(5));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let no_auto_sheet_2 = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let pending_sheet_title: String = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    let scheduled_seconds = stub.request_count();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let (due_roots_accepted, due_tree_written) = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let roots = lognotes_core::ai::weekly_review::week_roots(&store, &due_week.label)
            .expect("due roots");
        let written = roots.first().is_some_and(|root_id| {
            store
                .page_of_block(*root_id)
                .ok()
                .and_then(|page| store.page_blocks_all(page.id).ok())
                .is_some_and(|blocks| {
                    blocks
                        .iter()
                        .any(|block| block.content.starts_with("Reviewed the due week"))
                })
        });
        let accepted = store
            .ai_run_log()
            .expect("run log")
            .into_iter()
            .rev()
            .find(|row| {
                row.feature == "weekly_review"
                    && row.period == due_week.label
                    && row.accepted_at.is_some()
            })
            .is_some_and(|row| {
                row.complete == Some(true)
                    && row.outcome == lognotes_core::RunOutcome::Success
                    && row.billed
            });
        (roots.len() == 1 && accepted, written)
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/schedule/summary")
            .and_then(Value::as_str)
            == Some("Runs only when you start it.")
    });
    shot("ai-25-weekly-scheduled");
    check(
        "a missed weekly run prepares the due week behind the strip, purges with the modal, reopens and accepts",
        pending_label == expected_pending_label
            && pending_badge
            && no_auto_sheet
            && strip_text == "AI · Weekly review is ready to review"
            && purge_body.contains("Weekly review")
            && kept_after_cancel
            && purged_row
            && purged_hidden
            && no_auto_sheet_2
            && pending_sheet_title == format!("Weekly review · {}", due_week.label)
            && scheduled_seconds == 0
            && due_roots_accepted
            && due_tree_written,
        format!(
            "label={pending_label:?} expected={expected_pending_label:?} badge={pending_badge} auto={no_auto_sheet} strip={strip_text:?} purge={purge_body:?} kept={kept_after_cancel} purged={purged_row} hidden={purged_hidden} auto2={no_auto_sheet_2} title={pending_sheet_title:?} req={scheduled_seconds} roots_accepted={due_roots_accepted} written={due_tree_written}"
        ),
    );

    // ---- multi-day budget drop: partial notice, dates, counters and one request ----------
    let _ = stub.request_count();
    let mut big_blocks = Vec::new();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        for offset in 0..5 {
            let day = last_week.start + chrono::Duration::days(offset);
            let date = day.format("%Y-%m-%d").to_string();
            let page = store.ensure_journal_page(&date).expect("budget day");
            let id = store
                .insert_block(
                    page,
                    None,
                    &format!("BUDGET_BIG_{offset}_{}", "b".repeat(4096)),
                )
                .expect("budget block");
            big_blocks.push(id);
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","16"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","last_complete"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(16));
    wait_until(|| ai_setting("weekly_review", "week") == json!("last_complete"));
    let dropped_scope = weekly_scope_for(root, &last_week, today_date);
    let dropped_blocks = dropped_scope.truncated_input.blocks;
    let dropped_days = dropped_scope.truncated_input.days;
    let dropped_reply = {
        let source = dropped_scope
            .citable_blocks()
            .into_iter()
            .next()
            .map(|block| block.source_id)
            .expect("a kept source after budget drops");
        json!({
            "achievements": [{"text": "Budgeted line", "citations": [source]}]
        })
        .to_string()
    };
    stub.push(&dropped_reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let dropped_confirm = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let expected_dropped_confirm = dropped_scope.confirm_line(&host, "weekly-model");
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let dropped_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let dropped_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    let dropped_counters = driver::named_text(&QString::from("aiCounters"), 0).to_string();
    let dropped_requests = stub.request_count();
    let expected_dropped_notice = dropped_scope
        .partial_days_sentence()
        .expect("a dropped-day partial sentence");
    let expected_dropped_counters = format!(
        "input truncated: {dropped_blocks} {} across {dropped_days} {} not sent",
        if dropped_blocks == 1 {
            "block"
        } else {
            "blocks"
        },
        if dropped_days == 1 { "day" } else { "days" }
    );
    shot("ai-24b-weekly-partial-budget");
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        for id in big_blocks {
            store.delete_block(id).expect("remove budget block");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","64"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    check(
        "a multi-day budget drop reports dates, partial notice and counters with one provider request",
        dropped_days >= 2
            && dropped_blocks >= 2
            && dropped_confirm == expected_dropped_confirm
            && dropped_sentence == dropped_scope.success_sentence()
            && dropped_notice == expected_dropped_notice
            && dropped_counters == expected_dropped_counters
            && dropped_requests == 1,
        format!(
            "blocks={dropped_blocks} days={dropped_days} confirm={dropped_confirm:?} expected={expected_dropped_confirm:?} sentence={dropped_sentence:?} notice={dropped_notice:?} expected_notice={expected_dropped_notice:?} counters={dropped_counters:?} expected_counters={expected_dropped_counters:?} req={dropped_requests}"
        ),
    );

    // ---- provider failure, draft_button off and rejecting write nothing ------------------
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.draft_button","false"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .pointer("/settings")
            .and_then(Value::as_array)
            .is_some_and(|settings| {
                settings.iter().any(|setting| {
                    setting.get("key").and_then(Value::as_str) == Some("draft_button")
                        && setting.get("value").and_then(Value::as_bool) == Some(false)
                })
            })
    });
    let failure_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    stub.push("not json");
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let failure_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let failure_raw = driver::named_text(&QString::from("aiRaw"), 0).to_string();
    driver::click_named(&QString::from("aiCopy"), 0);
    wait_until(|| driver::named_text(&QString::from("aiCopy"), 0).to_string() == "Copied");
    let failure_clipboard = driver::clipboard_text().to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let failure_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Failure
                    && row.billed
                    && row.accepted_at.is_none()
                    && row.source_hash.is_some()
            })
        })
        .is_some();
    check(
        "provider failure writes nothing and shows the FetchError sentence with copyable raw reply",
        failure_text.contains("something unreadable")
            && failure_raw == "not json"
            && failure_clipboard == "not json"
            && failure_roots_after == failure_roots_before
            && failure_logged,
        format!(
            "text={failure_text:?} raw={failure_raw:?} clip={failure_clipboard:?} same={} logged={failure_logged}",
            failure_roots_after == failure_roots_before
        ),
    );

    // draft_button off hides Draft update in the sheet; rejecting writes no draft or review.
    stub.push(&reply);
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    let draft_hidden = !driver::visible(&QString::from("aiExtraAction"));
    let reject_roots_before = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let reject_roots_after = lognotes_core::ai::weekly_review::week_roots(
        &Store::open(root.join("lognotes.db")).expect("open store"),
        &week_label,
    )
    .expect("roots");
    let rejected_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store
                .page_by_name(lognotes_core::ai::weekly_review::PAGE_NAME)
                .ok()
                .flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            let no_draft = !blocks.iter().any(|block| block.content == "Manager update");
            let row = store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Success
                    && row.accepted_at.is_none()
            });
            Some(no_draft && row.is_some())
        })
        .unwrap_or(false);
    check(
        "draft_button off hides Draft update, and rejecting writes neither review nor draft",
        draft_hidden && reject_roots_before == reject_roots_after && rejected_row,
        format!(
            "hidden={draft_hidden} same={} row={rejected_row}",
            reject_roots_before == reject_roots_after
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.draft_button","true"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "draft_button") == json!(true));

    // ---- duplicate roots refuse before confirm -------------------------------------------
    let duplicate_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        let root_text = lognotes_core::ai::weekly_review::root_text(&week_label);
        vec![
            store.insert_block(page, None, &root_text).expect("dup one"),
            store.insert_block(page, None, &root_text).expect("dup two"),
        ]
    };
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let expected_duplicate =
        lognotes_core::ai::weekly_review::duplicate_roots_sentence(&week_label);
    let duplicate_no_body = !driver::visible(&QString::from("aiTreeList"));
    let requests_after_dup = stub.request_count();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == week_label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in duplicate_ids {
            store.delete_block(id).expect("remove duplicate root");
        }
    }
    check(
        "two roots for the week refuse before confirm with the fixed hint and a refused row",
        duplicate_text == expected_duplicate
            && duplicate_no_body
            && requests_after_dup == 0
            && duplicate_refused,
        format!(
            "text={duplicate_text:?} expected={expected_duplicate:?} no_body={duplicate_no_body} req={requests_after_dup} refused={duplicate_refused}"
        ),
    );

    // Switching weeks to a week with duplicate roots logs a refused row and keeps the selector.
    let _ = stub.request_count();
    let last_duplicate_ids = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .ensure_page(lognotes_core::ai::weekly_review::PAGE_NAME)
            .expect("page");
        let root_text = lognotes_core::ai::weekly_review::root_text(&last_week.label);
        vec![
            store
                .insert_block(page, None, &root_text)
                .expect("last dup one"),
            store
                .insert_block(page, None, &root_text)
                .expect("last dup two"),
        ]
    };
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let switch_duplicate_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let switch_duplicate_expected =
        lognotes_core::ai::weekly_review::duplicate_roots_sentence(&last_week.label);
    let switch_duplicate_selector = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let switch_duplicate_requests = stub.request_count();
    let switch_duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    let switch_duplicate_back =
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm;
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for id in last_duplicate_ids {
            store.delete_block(id).expect("remove last duplicate root");
        }
    }
    check(
        "switching weeks to duplicate roots refuses with a refused row, keeps the selector and switches back",
        switch_duplicate_text == switch_duplicate_expected
            && switch_duplicate_selector
            && switch_duplicate_requests == 0
            && switch_duplicate_refused
            && switch_duplicate_back,
        format!(
            "text={switch_duplicate_text:?} expected={switch_duplicate_expected:?} selector={switch_duplicate_selector} req={switch_duplicate_requests} refused={switch_duplicate_refused} back={switch_duplicate_back}"
        ),
    );

    // ---- single-day over budget refuses before sending -----------------------------------
    let over_day = last_week.end_string();
    let over_block = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store.ensure_journal_page(&over_day).expect("over day");
        store
            .insert_block(page, None, &"w".repeat(20 * 1024))
            .expect("huge block")
    };
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(16));
    let expected_over_stop = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let settings = lognotes_core::ai::weekly_review::WeeklyReviewSettings::from_store(&store)
            .expect("settings");
        match lognotes_core::ai::weekly_review::WeeklyScope::assemble(
            &store, &last_week, today_date, &settings,
        )
        .expect("assemble")
        {
            lognotes_core::ai::weekly_review::WeeklyAssembly::OverBudget(stop) => stop,
            lognotes_core::ai::weekly_review::WeeklyAssembly::Ready(_) => {
                panic!("expected an over-budget stop for the last complete week")
            }
        }
    };
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let switch_budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let switch_budget_selector = driver::visible(&QString::from("weeklyWeekCurrent"))
        && driver::visible(&QString::from("weeklyWeekLast"));
    let switch_budget_requests = stub.request_count();
    let switch_budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        });
    let switch_budget_row = switch_budget_refused.as_ref().is_some_and(|row| {
        row.source_hash.as_deref() == Some(expected_over_stop.source_hash.as_str())
    });
    driver::click_named(&QString::from("weeklyWeekCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm
    });
    let switch_budget_back =
        driver::named_text(&QString::from("aiConfirmLine"), 0).to_string() == expected_confirm;
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| {
        !driver::visible(&QString::from("aiErrorText"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let switch_budget_hint_reopen = driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let switch_budget_hint_requests = stub.request_count();
    check(
        "switching to an over-budget week logs a refused row with its source hash and keeps the selector usable",
        switch_budget_text == expected_over_stop.sentence
            && switch_budget_selector
            && switch_budget_requests == 0
            && switch_budget_row
            && switch_budget_back
            && switch_budget_hint_reopen
            && switch_budget_hint_requests == 0,
        format!(
            "text={switch_budget_text:?} expected={:?} selector={switch_budget_selector} req={switch_budget_requests} row={switch_budget_refused:?} hash={switch_budget_row} back={switch_budget_back} reopen={switch_budget_hint_reopen} hint_req={switch_budget_hint_requests}",
            expected_over_stop.sentence
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","last_complete"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "week") == json!("last_complete"));
    let requests_before_budget = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiErrorText")));
    let budget_text = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_no_body = !driver::visible(&QString::from("aiTreeList"));
    let budget_requests = stub.request_count();
    let budget_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Refused
                    && !row.billed
                    && row.accepted_at.is_none()
            })
        })
        .is_some();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        store.delete_block(over_block).expect("remove huge block");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.budget_kib","64"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "budget_kib") == json!(64));
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    shot("ai-24-weekly-refusals");
    check(
        "a single day over budget stops before sending with the fixed sentence and a refused row",
        budget_text.contains(&format!("{over_day} alone is "))
            && budget_text.contains("KiB, plus ")
            && budget_text.contains("of agenda and page names")
            && budget_text.contains("over the 16 KiB budget; nothing was sent")
            && budget_text.contains("Raise “Input budget” under Weekly review in Settings › AI")
            && budget_no_body
            && budget_requests == 0
            && requests_before_budget == 0
            && budget_refused,
        format!(
            "text={budget_text:?} no_body={budget_no_body} req={budget_requests} refused={budget_refused}"
        ),
    );

    // ---- empty week resolves locally, zero requests; restore the week's content after ----
    let empty_anchor = last_week.anchor_string(today_date);
    let last_scope = weekly_scope_for(root, &last_week, today_date);
    let mut saved_pages: Vec<(String, Vec<lognotes_core::NewBlock>)> = Vec::new();
    let mut saved_outside_agenda: Vec<(i64, Option<Marker>)> = Vec::new();
    if !last_scope.is_empty() {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        for page in store.journal_pages().expect("journal pages") {
            let Some(day) = page.journal_date.clone() else {
                continue;
            };
            if day < last_week.start_string() || day > last_week.end_string() {
                continue;
            }
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            let roots: Vec<lognotes_core::NewBlock> = blocks
                .iter()
                .filter(|block| block.parent_id.is_none())
                .map(|block| block_tree(&blocks, block.id))
                .collect();
            if !roots.is_empty() {
                saved_pages.push((day.clone(), roots));
            }
        }
        for row in store.agenda(&empty_anchor, 0).expect("agenda") {
            let in_week_day = row.journal_date.as_deref().is_some_and(|day| {
                day >= last_week.start_string().as_str() && day <= last_week.end_string().as_str()
            });
            if !in_week_day {
                saved_outside_agenda.push((row.block.id, row.block.marker));
            }
            let _ = store.set_marker(row.block.id, Some(Marker::Done));
        }
        for page in store.journal_pages().expect("journal pages") {
            let Some(day) = page.journal_date.clone() else {
                continue;
            };
            if day < last_week.start_string() || day > last_week.end_string() {
                continue;
            }
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            for id in blocks
                .iter()
                .filter(|block| block.parent_id.is_none())
                .map(|block| block.id)
                .collect::<Vec<_>>()
            {
                store.delete_block(id).expect("clear week block");
            }
        }
    }
    let requests_before_empty = stub.request_count();
    driver::click_named(&QString::from("weeklyReviewButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let empty_switch_started_confirm = driver::visible(&QString::from("aiConfirmLine"));
    driver::click_named(&QString::from("weeklyWeekLast"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    let empty_sentence = driver::named_text(&QString::from("aiSentence"), 0).to_string();
    let expected_empty = lognotes_core::ai::weekly_review::empty_local_sentence(&last_week.label);
    let empty_no_body = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    let empty_close_only = driver::visible(&QString::from("aiResultClose"))
        && !driver::visible(&QString::from("aiAccept"));
    let empty_requests = stub.request_count();
    let empty_setting_unchanged = ai_setting("weekly_review", "week") == json!("current");
    let empty_row = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                row.feature == "weekly_review"
                    && row.period == last_week.label
                    && row.outcome == lognotes_core::RunOutcome::Empty
            })
        });
    let empty_run = empty_row.as_ref().is_some_and(|row| {
        !row.billed
            && row.source_hash.is_some()
            && row.schedule_period.as_deref() == Some(last_week.label.as_str())
            && row.accepted_at.is_none()
    });
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    // Restore the content and agenda markers before the remaining livetest steps.
    if !saved_pages.is_empty() || !saved_outside_agenda.is_empty() {
        let mut store = Store::open(root.join("lognotes.db")).expect("open restore store");
        let mut ops = Vec::new();
        for (day, roots) in &saved_pages {
            ops.push(lognotes_core::ai::CompositeOp::InsertTree {
                page: lognotes_core::ai::PageRef::Journal(day.clone()),
                parent_id: None,
                after: None,
                roots: roots.clone(),
            });
        }
        if !ops.is_empty() {
            store.apply_composite(&ops).expect("restore week trees");
        }
        for (block_id, marker) in saved_outside_agenda {
            if store.page_of_block(block_id).is_ok() {
                store.set_marker(block_id, marker).expect("restore marker");
            }
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.week","current"]"#),
    );
    wait_until(|| ai_setting("weekly_review", "week") == json!("current"));
    check(
        "switching to an empty week resolves locally with the empty sentence, Close only, zero requests and an unbilled empty row",
        empty_switch_started_confirm
            && empty_sentence == expected_empty
            && empty_no_body
            && empty_close_only
            && empty_requests == 0
            && requests_before_empty == 0
            && empty_setting_unchanged
            && empty_run,
        format!(
            "started={empty_switch_started_confirm} sentence={empty_sentence:?} expected={expected_empty:?} no_body={empty_no_body} close_only={empty_close_only} req={empty_requests} setting={empty_setting_unchanged} row={empty_row:?}"
        ),
    );

    // Turn Weekly review off at the end and restore the saved provider config.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.weekly_review.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("weekly_review")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::settle();
    let final_hidden = !driver::visible(&QString::from("weeklyReviewButton"));
    check(
        "turning Weekly review off hides the entry buttons",
        final_hidden,
        format!("hidden={final_hidden}"),
    );
    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

pub(super) fn digest_scope_for(
    root: &std::path::Path,
    page_name: &str,
    full: bool,
) -> lognotes_core::ai::project_digest::ProjectDigestScope {
    let store = Store::open(root.join("lognotes.db")).expect("open the digest store");
    let settings = lognotes_core::ai::project_digest::ProjectDigestSettings::from_store(&store)
        .expect("digest settings");
    match lognotes_core::ai::project_digest::ProjectDigestScope::assemble(
        &store, page_name, full, &settings,
    )
    .expect("assemble digest scope")
    {
        lognotes_core::ai::project_digest::ProjectDigestAssembly::Ready(scope) => scope,
        other => panic!("digest scope not ready: {other:?}"),
    }
}

pub(super) fn run_project_digest(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    let config_path = root.join("lognotes-ai.json");
    let saved_config = root.join("lognotes-ai.json.digest-saved");
    let hidden_config = root.join("lognotes-ai.json.digest-hidden");
    let _ = std::fs::remove_file(&hidden_config);
    let _ = std::fs::remove_file(&saved_config);
    let _ = std::fs::rename(&config_path, &saved_config);
    let stub = start_day_close_stub();
    write_ai_config(root, stub.port, "digest-model", true);
    let today_date = chrono::Local::now().date_naive();
    let today = today_date.format("%Y-%m-%d").to_string();
    let older = (today_date - chrono::Days::new(3))
        .format("%Y-%m-%d")
        .to_string();
    let newer = (today_date - chrono::Days::new(2))
        .format("%Y-%m-%d")
        .to_string();
    let page_name = "Digest Project";

    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }
    // Seed a project page with linked days and one open agent task, plus an empty-reply project.
    let (project_id, agent_task_id) = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open digest seed store");
        let project = store.ensure_page(page_name).expect("project page");
        store
            .insert_block(project, None, "Human note stays")
            .expect("human note");
        let old_page = store.ensure_journal_page(&older).expect("old day");
        store
            .insert_block(old_page, None, "Worked on [[Digest Project]] cache")
            .expect("older source");
        let new_page = store.ensure_journal_page(&newer).expect("new day");
        store
            .insert_block(new_page, None, "[[Digest Project]] importer landed")
            .expect("newer source");
        let today_page = store.ensure_journal_page(&today).expect("today");
        let root_id = store
            .insert_block(today_page, None, "[agent] [[Digest Project]] tasks")
            .expect("agent root");
        let task = store
            .insert_block(
                today_page,
                Some(root_id),
                &format!("Review cache [[{older}]]"),
            )
            .expect("agent task");
        store.indent(task).expect("indent agent task");
        store
            .set_marker(task, Some(lognotes_core::Marker::Todo))
            .expect("todo");
        // A second project for the empty-reply / advance-only step.
        let empty_page = store.ensure_page("Empty Digest").expect("empty project");
        store
            .insert_block(empty_page, None, "Empty project note")
            .expect("note");
        let empty_day = (today_date - chrono::Days::new(1))
            .format("%Y-%m-%d")
            .to_string();
        let empty_journal = store.ensure_journal_page(&empty_day).expect("empty day");
        store
            .insert_block(empty_journal, None, "Worked on [[Empty Digest]]")
            .expect("empty source");
        (project, task)
    };
    let _ = project_id;
    let _ = agent_task_id;

    // Open Settings so the provider is read, then enable Project digest.
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    wait_until(|| {
        ai_state()
            .pointer("/provider/status")
            .and_then(Value::as_str)
            == Some("valid")
    });
    let feature_off_hidden = ai_feature("project_digest")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(false);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.enabled","true"]"#),
    );
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    driver::settle();
    let feature = ai_feature("project_digest");
    let setting = |key: &str| -> Value {
        feature
            .get("settings")
            .and_then(Value::as_array)
            .and_then(|settings| {
                settings
                    .iter()
                    .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    };
    let schema_ok = feature.get("title").and_then(Value::as_str) == Some("Project digest")
        && feature.get("blurb").and_then(Value::as_str)
            == Some(
                "Refreshes a project page's digest and tasks from the journal entries that link it.",
            )
        && feature.get("leaves_the_machine").and_then(Value::as_str)
            == Some(
                "the project page's notes, its current digest, its open tasks (agent tasks included), and the journal blocks that link it since the last refresh (all linked history for full re-synthesis).",
            )
        && setting("schedule").get("value")
            == Some(&json!({"mode": "manual", "day": "mon", "time": "08:00"}))
        && feature.pointer("/schedule/summary").and_then(Value::as_str)
            == Some("Runs only when you start it.")
        && setting("mode").get("value") == Some(&json!("review"))
        && setting("mode").get("label").and_then(Value::as_str) == Some("Mode")
        && setting("budget_kib").get("value") == Some(&json!(64))
        && setting("budget_kib").get("min").and_then(Value::as_f64) == Some(16.0)
        && setting("budget_kib").get("max").and_then(Value::as_f64) == Some(256.0)
        && setting("budget_kib").get("step").and_then(Value::as_f64) == Some(8.0)
        && setting("budget_kib").get("unit").and_then(Value::as_str) == Some("KiB")
        && setting("brief").get("label").and_then(Value::as_str) == Some("Brief")
        && setting("timeline").get("label").and_then(Value::as_str) == Some("Timeline")
        && setting("tasks").get("label").and_then(Value::as_str) == Some("Tasks created")
        && setting("close_tasks").get("label").and_then(Value::as_str) == Some("Tasks to close")
        && setting("max_tasks").get("label").and_then(Value::as_str) == Some("Tasks per refresh")
        && setting("max_tasks").get("value") == Some(&json!(5))
        && setting("max_tasks").get("min").and_then(Value::as_f64) == Some(1.0)
        && setting("max_tasks").get("max").and_then(Value::as_f64) == Some(20.0);
    let generic_history_hidden =
        !driver::visible(&QString::from("aiFeatureHistory_project_digest"));
    check(
        "Project digest settings render the Designer schema and hide the generic history line",
        schema_ok && generic_history_hidden && feature_off_hidden,
        format!(
            "schema={schema_ok} history_hidden={generic_history_hidden} off={feature_off_hidden}"
        ),
    );

    // ---- page header, menu, opt-in, and /digest -------------------------------------------
    driver::close_settings();
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from(page_name));
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::journal_property(&QString::from("page_name")).to_string() == page_name
    });
    driver::settle();
    wait_until(|| driver::visible(&QString::from("projectDigestRefreshButton")));
    let page_button = driver::visible(&QString::from("projectDigestRefreshButton"))
        && driver::visible(&QString::from("projectDigestMenuButton"));
    let refresh_name = driver::accessible(
        &QString::from("projectDigestRefreshButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    let refresh_desc = driver::accessible(
        &QString::from("projectDigestRefreshButton"),
        0,
        &QString::from("description"),
    )
    .to_string();
    let menu_name = driver::accessible(
        &QString::from("projectDigestMenuButton"),
        0,
        &QString::from("name"),
    )
    .to_string();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuRefresh")));
    let menu_items = driver::named_text(&QString::from("digestMenuRefresh"), 0).to_string()
        == "Refresh digest"
        && driver::named_text(&QString::from("digestMenuFull"), 0).to_string()
            == "Full re-synthesis…"
        && driver::named_text(&QString::from("digestMenuOptIn"), 0)
            .to_string()
            .contains("Include in scheduled refresh");
    let opt_in_checked_before = driver::accessible(
        &QString::from("digestMenuOptIn"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    driver::click_named(&QString::from("digestMenuOptIn"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.get("name").and_then(Value::as_str) == Some(page_name))
            })
    });
    driver::settle();
    let opted_after_toggle = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .map(|items| items.len())
        .unwrap_or(0);
    check(
        "the page header shows Refresh digest + menu and the menu opts the project in",
        page_button
            && refresh_name == "Refresh digest"
            && refresh_desc == "With AI. Updates this page's digest from linked journal entries."
            && menu_name == format!("Digest actions for {page_name}")
            && menu_items
            && opt_in_checked_before != "true"
            && opted_after_toggle == 1,
        format!(
            "button={page_button} name={refresh_name:?} desc={refresh_desc:?} menu={menu_name:?} items={menu_items} checked={opt_in_checked_before:?} opted={opted_after_toggle}"
        ),
    );

    // /digest in a block on the named page clears the token and opens the flow.
    let human_text_before = driver::rendered_text(0).to_string();
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from(" /digest"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::visible(&QString::from("aiConfirmLine"))
            || driver::visible(&QString::from("aiResultClose"))
    });
    driver::settle();
    let slash_confirm_open = driver::visible(&QString::from("aiConfirmLine"));
    let sheet_json: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let slash_sheet_title = sheet_json
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let slash_blocks_clean = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let contents: Vec<String> = store
            .page_blocks_all(page)
            .expect("blocks")
            .into_iter()
            .map(|block| block.content)
            .collect();
        contents
            .iter()
            .any(|text| text.trim() == "Human note stays")
            && !contents.iter().any(|text| text.contains("/digest"))
    };
    let human_text_after = driver::editor_text(0).to_string();
    let _ = (human_text_before, human_text_after);
    check(
        "/digest on a named page clears the token and opens the confirm sheet",
        slash_confirm_open
            && slash_sheet_title == format!("Project digest · {page_name}")
            && slash_blocks_clean,
        format!("open={slash_confirm_open} title={slash_sheet_title:?} clean={slash_blocks_clean}"),
    );

    // ---- incremental refresh: confirm, result, accept, undo/redo ---------------------------
    let scope = digest_scope_for(root, page_name, false);
    let host = ai_state()
        .pointer("/provider/host")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let expected_confirm = scope.confirm_line(&host, "digest-model");
    let older_block = scope
        .days
        .iter()
        .find(|day| day.date == older)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("older source id");
    let newer_block = scope
        .days
        .iter()
        .find(|day| day.date == newer)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("newer source id");
    let rows_before = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("log")
        .len();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let confirm_focus = driver::focus_name().to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let rows_after_cancel = Store::open(root.join("lognotes.db"))
        .expect("open store")
        .ai_run_log()
        .expect("log")
        .len();
    let cancel_requests = stub.request_count();
    let focus_back = driver::focus_name().to_string();
    check(
        "the confirm line names the project, range, context and destination and Cancel writes nothing",
        confirm_line == expected_confirm
            && confirm_line.contains(&format!("Sending {page_name}: 2 source days ({older}…{newer}); page notes, current digest and open tasks included; to {host} · digest-model."))
            && confirm_focus == "aiConfirmCancel"
            && rows_before == rows_after_cancel
            && cancel_requests == 0
            && focus_back == "projectDigestRefreshButton",
        format!(
            "line={confirm_line:?} expected={expected_confirm:?} focus={confirm_focus:?} rows={rows_before}/{rows_after_cancel} req={cancel_requests} back={focus_back:?}"
        ),
    );

    let reply = json!({
        "brief": {
            "current_state": [{"text": "Cache lives in core", "citations": [older_block]}],
            "decisions": [{"text": "SQLite is truth", "citations": [older_block]}],
            "open_questions": []
        },
        "timeline": [
            {"text": "Cache work", "citations": [older_block]},
            {"text": "Importer landed", "citations": [newer_block]}
        ],
        "tasks": [{"text": "Ship digest refresh", "citations": [older_block, newer_block]}],
        "close_tasks": [{"id": "t1"}]
    })
    .to_string();
    stub.push(&reply);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    wait_until(|| {
        driver::focus_name().to_string() == "aiTreeList"
            || driver::focus_name().to_string() == "aiTreeRow"
    });
    driver::settle();
    let result_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let result_sentence = result_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let line_count = driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name"))
        .to_string()
        .len();
    let mut badges = Vec::new();
    for index in 0..8 {
        let text = driver::named_text(&QString::from("aiTreeBadgeText"), index).to_string();
        if !text.is_empty() {
            badges.push(text);
        }
    }
    let task_note = driver::named_text(&QString::from("aiTreeNote"), 0).to_string();
    let first_citation = driver::named_text(&QString::from("aiTreeCitations"), 0).to_string();
    let row0_name =
        driver::accessible(&QString::from("aiTreeRow"), 0, &QString::from("name")).to_string();
    let count_label = driver::named_text(&QString::from("aiCount"), 0).to_string();
    let _ = line_count;
    shot("ai-30-digest-result");
    check(
        "the digest result shows the ordered body, task source day, citations and accessible name",
        result_sentence
            == format!("Drafted a refresh of {page_name} from 2 source days ({older}…{newer}).")
            && badges
                == vec![
                    "Current state",
                    "Decisions",
                    "Timeline",
                    "Timeline",
                    "Tasks created",
                    "Tasks to close",
                ]
            && task_note == format!("Source day {newer}")
            && first_citation == format!("[[{older}]]")
            && row0_name.contains("Cache lives in core")
            && row0_name.contains("Current state")
            && row0_name.contains(&format!("[[{older}]]"))
            && count_label == "6 of 6 selected",
        format!(
            "sentence={result_sentence:?} badges={badges:?} note={task_note:?} first={first_citation:?} row0={row0_name:?} count={count_label:?}"
        ),
    );
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let after_accept = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        let today_blocks = store.page_blocks_all(today_page).expect("today blocks");
        (
            blocks
                .iter()
                .any(|b| b.content.trim() == "Human note stays"),
            blocks
                .iter()
                .any(|b| b.content == "## Agent digest (auto-generated)"),
            blocks
                .iter()
                .any(|b| b.content.contains("Cache lives in core")),
            blocks
                .iter()
                .filter(|b| b.content.starts_with(&format!("{older}: ")))
                .count(),
            today_blocks
                .iter()
                .any(|b| b.content.contains("Ship digest refresh")),
            today_blocks.iter().any(|b| {
                b.content.contains("Review cache") && b.marker == Some(lognotes_core::Marker::Done)
            }),
        )
    };
    check(
        "Accept writes the digest, keeps human notes, creates the [agent] task and closes the named one",
        after_accept == (true, true, true, 1, true, true),
        format!("after={after_accept:?}"),
    );
    // One undo, then redo to keep the digest for the later steps.
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let after_undo = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        let today_blocks = store.page_blocks_all(today_page).expect("today blocks");
        (
            blocks
                .iter()
                .any(|b| b.content.trim() == "Human note stays"),
            !blocks
                .iter()
                .any(|b| b.content == "## Agent digest (auto-generated)"),
            !today_blocks
                .iter()
                .any(|b| b.content.contains("Ship digest refresh")),
            today_blocks.iter().any(|b| {
                b.content.contains("Review cache") && b.marker == Some(lognotes_core::Marker::Todo)
            }),
        )
    };
    check(
        "one Ctrl+Z restores the page and the journal together",
        after_undo == (true, true, true, true),
        format!("undo={after_undo:?}"),
    );
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    let _ = stub.request_count();

    // Nothing new: local empty row, zero calls, Close only.
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    let nothing_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let nothing_sentence = nothing_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let nothing_calls = stub.request_count();
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    check(
        "nothing new reports the sentence with zero provider calls and no body",
        nothing_sentence == format!("Nothing new since {newer}; no provider call was made.")
            && nothing_calls == 0,
        format!("sentence={nothing_sentence:?} calls={nothing_calls}"),
    );

    // ---- hand-edited warning and two-step replace -----------------------------------------
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        let line = blocks
            .iter()
            .find(|block| block.content.contains("Cache lives in core"))
            .expect("brief line");
        store
            .update_content(line.id, "Cache lives in core (hand edit)")
            .expect("hand edit");
        let today_page = store
            .journal_page(&today)
            .expect("today")
            .expect("exists")
            .id;
        store
            .insert_block(today_page, None, "New [[Digest Project]] source")
            .expect("new source");
    }
    let scope2 = digest_scope_for(root, page_name, false);
    let today_block = scope2
        .days
        .iter()
        .find(|day| day.date == today)
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("today source id");
    let reply2 = json!({
        "brief": {"current_state": [{"text": "Cache lives in core updated", "citations": [today_block]}]},
        "timeline": [{"text": "Digest refreshed", "citations": [today_block]}]
    })
    .to_string();
    stub.push(&reply2);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let warning_text = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let accept_before = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    let still_open_confirm = driver::visible(&QString::from("aiTreeList"));
    let accept_replace = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let hand_edit_still = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "Cache lives in core (hand edit)")
    };
    // Esc backs out of replace to the result with checks intact.
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let back_to_result = driver::visible(&QString::from("aiTreeList"))
        && driver::named_text(&QString::from("aiAccept"), 0).to_string() == "Accept";
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let replaced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name(page_name)
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("blocks");
        blocks
            .iter()
            .any(|block| block.content.contains("Cache lives in core updated"))
            && !blocks
                .iter()
                .any(|block| block.content == "Cache lives in core (hand edit)")
    };
    check(
        "a hand-edited digest warns and requires Replace the digest; Esc returns and the second press writes",
        warning_text.contains("was edited by hand")
            && accept_before == "Accept"
            && still_open_confirm
            && accept_replace == "Replace the digest"
            && hand_edit_still
            && back_to_result
            && replaced,
        format!(
            "warning={warning_text:?} before={accept_before:?} open={still_open_confirm} replace={accept_replace:?} still={hand_edit_still} back={back_to_result} replaced={replaced}"
        ),
    );

    // Full re-synthesis from the page menu always confirms with its larger scope and Cancel sends nothing.
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuFull")));
    driver::click_named(&QString::from("digestMenuFull"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    wait_until(|| driver::focus_name().to_string() == "aiConfirmCancel");
    let full_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let full_warning = driver::named_text(&QString::from("digestFullWarning"), 0).to_string();
    let full_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| !driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let full_calls = stub.request_count();
    let full_focus_back = driver::focus_name().to_string();
    check(
        "Full re-synthesis warns with the larger scope, labels its Send button and Cancel sends nothing",
        full_line.starts_with(&format!("Sending {page_name} in full: 3 source days ("))
            && full_warning.contains("Full re-synthesis reads all 3 linked source days again")
            && full_warning.ends_with(").")
            && full_send == "Send full re-synthesis"
            && full_calls == 0
            && full_focus_back == "projectDigestRefreshButton",
        format!(
            "line={full_line:?} warning={full_warning:?} send={full_send:?} calls={full_calls} back={full_focus_back:?}"
        ),
    );

    // ---- empty reply and advance-only ----------------------------------------------------
    let empty_scope = digest_scope_for(root, "Empty Digest", false);
    let empty_block = empty_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("empty project source id");
    let _ = empty_block;
    stub.push("{}");
    driver::call_journal(&QString::from("open_page"), &QString::from("Empty Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Empty Digest"
    });
    driver::settle();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiResultExtraAction")));
    driver::settle();
    let empty_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let empty_sentence = empty_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let advance_label = driver::named_text(&QString::from("aiResultExtraAction"), 0).to_string();
    let empty_close_focus = driver::focus_name().to_string();
    driver::click_named(&QString::from("aiResultExtraAction"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultExtraAction")));
    driver::settle();
    let advanced = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Empty Digest")
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content.starts_with("Last consolidated:"))
    };
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let advance_undone = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Empty Digest")
            .expect("page")
            .expect("exists")
            .id;
        !store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    check(
        "an empty model reply prepares the advance-only sheet and Mark consolidated writes only the marker with one undo",
        empty_sentence == "The model found nothing to consolidate from 1 source day."
            && advance_label
                == format!(
                    "Mark consolidated through {} anyway",
                    (today_date - chrono::Days::new(1)).format("%Y-%m-%d")
                )
            && empty_close_focus == "aiResultClose"
            && advanced
            && advance_undone,
        format!(
            "sentence={empty_sentence:?} label={advance_label:?} focus={empty_close_focus:?} advanced={advanced} undone={advance_undone}"
        ),
    );

    // ---- Refresh all: all opt-in projects with nothing new needs zero calls ----------------
    // Empty Digest is up to date; opt Digest Project in too (it is up to date through today).
    driver::call_journal(&QString::from("open_page"), &QString::from(page_name));
    wait_until(|| driver::journal_property(&QString::from("page_name")).to_string() == page_name);
    driver::settle();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuOptIn")));
    let already_opted = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some(page_name))
        });
    if !already_opted {
        driver::click_named(&QString::from("digestMenuOptIn"), 0);
        wait_until(|| {
            ai_feature("project_digest")
                .pointer("/opted_in_projects")
                .and_then(Value::as_array)
                .is_some_and(|items| items.len() >= 1)
        });
    } else {
        driver::press_key(key::ESCAPE, modifier::NONE);
        driver::settle();
    }
    // Empty Digest is not opted in yet; opt it in from its menu.
    driver::call_journal(&QString::from("open_page"), &QString::from("Empty Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Empty Digest"
    });
    driver::settle();
    if !ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some("Empty Digest"))
        })
    {
        driver::click_named(&QString::from("projectDigestMenuButton"), 0);
        wait_until(|| driver::visible(&QString::from("digestMenuOptIn")));
        driver::click_named(&QString::from("digestMenuOptIn"), 0);
        wait_until(|| {
            ai_feature("project_digest")
                .pointer("/opted_in_projects")
                .and_then(Value::as_array)
                .is_some_and(|items| items.len() >= 2)
        });
    }
    let _ = stub.request_count();
    if driver::visible(&QString::from("settingsPage")) {
        driver::close_settings();
        driver::settle();
    }
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    driver::settle();
    let refresh_all_visible = driver::visible(&QString::from("aiProjectDigestRefreshAll"));
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    let batch_sheet: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("ai_sheet")).to_string())
            .unwrap_or(Value::Null);
    let batch_title = batch_sheet
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_sentence = batch_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_calls = stub.request_count();
    let calls_before_batch = 0usize;
    driver::click_named(&QString::from("aiResultClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiResultClose")));
    driver::settle();
    check(
        "Refresh all with nothing new skips confirm, makes zero calls and summarizes the batch",
        refresh_all_visible
            && batch_title == "Refresh all opted-in projects"
            && batch_sentence.contains("nothing new")
            && batch_calls == calls_before_batch,
        format!(
            "title={batch_title:?} sentence={batch_sentence:?} calls={batch_calls}/{calls_before_batch}"
        ),
    );

    if driver::visible(&QString::from("aiBackButton")) {
        driver::click_named(&QString::from("aiBackButton"), 0);
        driver::settle();
    }
    driver::close_settings();
    driver::settle();
    // ---- Auto mode: manual refresh applies without a sheet and announces on the note line ----
    let auto_day = (today_date - chrono::Days::new(4))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open auto seed store");
        let page = store.ensure_page("Auto Digest").expect("auto page");
        store
            .insert_block(page, None, "Auto human note")
            .expect("auto note");
        let day = store.ensure_journal_page(&auto_day).expect("auto day");
        store
            .insert_block(day, None, "Worked on [[Auto Digest]] today")
            .expect("auto source");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    driver::call_journal(&QString::from("open_page"), &QString::from("Auto Digest"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Auto Digest"
    });
    driver::settle();
    let auto_scope = digest_scope_for(root, "Auto Digest", false);
    let auto_source = auto_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("auto source id");
    let auto_reply = json!({
        "brief": {"current_state": [{"text": "Auto brief line", "citations": [auto_source]}]},
        "timeline": [{"text": "Auto timeline", "citations": [auto_source]}],
        "tasks": [{"text": "Auto task", "citations": [auto_source]}]
    })
    .to_string();
    let _ = stub.request_count();
    stub.push(&auto_reply);
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| note().contains("Ctrl+Z undoes it."));
    driver::settle();
    let auto_note = note();
    let auto_no_sheet = !driver::visible(&QString::from("aiConfirmLine"))
        && !driver::visible(&QString::from("aiTreeList"));
    let auto_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Auto Digest")
            .expect("page")
            .expect("exists")
            .id;
        store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let auto_undone = {
        let store = Store::open(root.join("lognotes.db")).expect("open store");
        let page = store
            .page_by_name("Auto Digest")
            .expect("page")
            .expect("exists")
            .id;
        !store
            .page_blocks_all(page)
            .expect("blocks")
            .iter()
            .any(|block| block.content == "## Agent digest (auto-generated)")
    };
    check(
        "Auto mode applies without a sheet, reports on the note line with Ctrl+Z and never clears the brief",
        auto_note
            == format!(
                "Refreshed Auto Digest through {auto_day}: 1 task created. Ctrl+Z undoes it."
            )
            && auto_no_sheet
            && auto_written
            && auto_undone,
        format!(
            "note={auto_note:?} no_sheet={auto_no_sheet} written={auto_written} undone={auto_undone}"
        ),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));

    // ---- Over-budget fixed context: hint sentence, zero calls, names the budget setting ----
    let budget_day = (today_date - chrono::Days::new(5))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open budget store");
        let page = store.ensure_page("Tiny Budget").expect("budget page");
        store
            .insert_block(page, None, &"x".repeat(20_000))
            .expect("huge note");
        let day = store.ensure_journal_page(&budget_day).expect("budget day");
        store
            .insert_block(day, None, "Worked on [[Tiny Budget]]")
            .expect("budget source");
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(16));
    driver::call_journal(&QString::from("open_page"), &QString::from("Tiny Budget"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Tiny Budget"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let budget_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let budget_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(64));
    check(
        "fixed context over budget shows the explained refusal naming the budget setting with zero calls",
        budget_hint.starts_with("[[Tiny Budget]] context alone is")
            && budget_hint.contains("over the 16 KiB budget; nothing was sent.")
            && budget_hint.contains("Raise Input budget under Project digest in Settings › AI")
            && budget_calls == 0,
        format!("hint={budget_hint:?} calls={budget_calls}"),
    );

    // ---- Clear the existing brief through the warning/Replace gate ------------------------
    let clear_brief_day = (today_date - chrono::Days::new(7))
        .format("%Y-%m-%d")
        .to_string();
    let clear_brief_new = (today_date - chrono::Days::new(6))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open clear brief store");
        let page = store
            .ensure_page("Clear Brief Project")
            .expect("clear brief page");
        store
            .insert_block(page, None, "Clear brief human note")
            .expect("clear brief note");
        let old_journal = store
            .ensure_journal_page(&clear_brief_day)
            .expect("clear brief old day");
        store
            .insert_block(old_journal, None, "Worked on [[Clear Brief Project]] old")
            .expect("clear brief old source");
        let new_journal = store
            .ensure_journal_page(&clear_brief_new)
            .expect("clear brief new day");
        store
            .insert_block(new_journal, None, "Worked on [[Clear Brief Project]] new")
            .expect("clear brief new source");
        store
            .apply_consolidation(&lognotes_core::ConsolidationRequest {
                page: "Clear Brief Project".to_string(),
                through: clear_brief_day.clone(),
                brief: lognotes_core::Brief {
                    current_state: vec![lognotes_core::BriefItem {
                        text: "Old brief line".to_string(),
                        sources: vec![clear_brief_day.clone()],
                    }],
                    ..Default::default()
                },
                timeline_entries: Vec::new(),
                tasks_to_create: Vec::new(),
                task_updates: Vec::new(),
                clear_brief: false,
                expected_base: None,
            })
            .expect("seed clear brief digest");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Clear Brief Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Clear Brief Project"
    });
    driver::settle();
    let clear_scope = digest_scope_for(root, "Clear Brief Project", false);
    let clear_source = clear_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("clear brief source id");
    stub.push(
        &json!({"tasks": [{"text": "Clear brief task", "citations": [clear_source]}]}).to_string(),
    );
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let clear_available = driver::visible(&QString::from("digestClearBrief"));
    let clear_warning_before = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    driver::click_named(&QString::from("digestClearBrief"), 0);
    driver::settle();
    let clear_warning_after = driver::named_text(&QString::from("aiWarningText"), 0).to_string();
    let clear_accept_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    driver::settle();
    let clear_replace_label = driver::named_text(&QString::from("aiAccept"), 0).to_string();
    let clear_confirm_open = driver::visible(&QString::from("aiTreeList"));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let clear_applied = {
        let store = Store::open(root.join("lognotes.db")).expect("open clear brief store");
        let page = store
            .page_by_name("Clear Brief Project")
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("clear brief blocks");
        !blocks
            .iter()
            .any(|block| block.content.contains("Old brief line"))
            && blocks
                .iter()
                .any(|block| block.content.starts_with("Last consolidated:"))
    };
    check(
        "ticking Clear the existing brief triggers the warning and Replace the digest confirmation and clears the brief",
        clear_available
            && clear_warning_before.is_empty()
            && clear_warning_after.contains("predates the run history")
            && clear_accept_label == "Accept"
            && clear_replace_label == "Replace the digest"
            && clear_confirm_open
            && clear_applied,
        format!(
            "available={clear_available} before={clear_warning_before:?} after={clear_warning_after:?} accept={clear_accept_label:?} replace={clear_replace_label:?} open={clear_confirm_open} applied={clear_applied}"
        ),
    );

    // ---- Duplicate digest sections: explained hint, refused row and no provider call -------
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open duplicate store");
        let page = store
            .ensure_page("Duplicate Digest")
            .expect("duplicate page");
        store
            .insert_block(page, None, "## Agent digest (auto-generated)")
            .expect("first digest heading");
        store
            .insert_block(page, None, "## Agent digest (auto-generated)")
            .expect("second digest heading");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Duplicate Digest"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Duplicate Digest"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let duplicate_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let duplicate_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    let duplicate_refused = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Duplicate Digest").ok().flatten()?;
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .filter(|row| row.feature == "project_digest" && row.subject_id == Some(page.id))
                .max_by_key(|row| row.id)
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Refused
                && !row.billed
                && row.sentence == "refused, duplicate digest sections"
        });
    check(
        "duplicate digest sections show the explained hint, log refused and make zero calls",
        duplicate_hint
            == "There is more than one “Agent digest (auto-generated)” section on Duplicate Digest. Delete the extra ones, then refresh again; nothing was written."
            && duplicate_calls == 0
            && duplicate_refused,
        format!("hint={duplicate_hint:?} calls={duplicate_calls} refused={duplicate_refused}"),
    );

    // ---- Full re-synthesis over budget refuses before sending -----------------------------
    let full_budget_day1 = (today_date - chrono::Days::new(9))
        .format("%Y-%m-%d")
        .to_string();
    let full_budget_day2 = (today_date - chrono::Days::new(8))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open full budget store");
        store.ensure_page("Full Budget").expect("full budget page");
        for date in [&full_budget_day1, &full_budget_day2] {
            let page = store.ensure_journal_page(date).expect("full budget day");
            store
                .insert_block(
                    page,
                    None,
                    &format!("[[Full Budget]] {}", "f".repeat(40_000)),
                )
                .expect("full budget source");
        }
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Full Budget"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Full Budget"
    });
    driver::settle();
    let _ = stub.request_count();
    driver::click_named(&QString::from("projectDigestMenuButton"), 0);
    wait_until(|| driver::visible(&QString::from("digestMenuFull")));
    driver::click_named(&QString::from("digestMenuFull"), 0);
    wait_until(|| driver::visible(&QString::from("aiClose")));
    driver::settle();
    let full_budget_hint = driver::named_text(&QString::from("aiErrorText"), 0).to_string();
    let full_budget_calls = stub.request_count();
    driver::click_named(&QString::from("aiClose"), 0);
    wait_until(|| !driver::visible(&QString::from("aiClose")));
    driver::settle();
    check(
        "full re-synthesis over budget explains the full history and makes zero calls",
        full_budget_hint.starts_with("The full history is")
            && full_budget_hint.contains("over the 64 KiB budget; nothing was sent.")
            && full_budget_hint
                .contains("Raise Input budget under Project digest in Settings › AI")
            && full_budget_calls == 0,
        format!("hint={full_budget_hint:?} calls={full_budget_calls}"),
    );

    // ---- Deferral: later days wait for the next refresh -----------------------------------
    let deferred_day1 = (today_date - chrono::Days::new(11))
        .format("%Y-%m-%d")
        .to_string();
    let deferred_day2 = (today_date - chrono::Days::new(10))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open deferred store");
        store
            .ensure_page("Deferred Project")
            .expect("deferred page");
        for date in [&deferred_day1, &deferred_day2] {
            let page = store.ensure_journal_page(date).expect("deferred day");
            store
                .insert_block(
                    page,
                    None,
                    &format!("[[Deferred Project]] {}", "d".repeat(9000)),
                )
                .expect("deferred source");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","16"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(16));
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Deferred Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Deferred Project"
    });
    driver::settle();
    let deferred_scope = digest_scope_for(root, "Deferred Project", false);
    let deferred_source1 = deferred_scope
        .days
        .iter()
        .flat_map(|day| day.blocks.iter())
        .map(|block| block.source_id.clone())
        .next()
        .expect("deferred source one");
    let deferred_notice_expected = deferred_scope.deferred_sentence().expect("deferred notice");
    stub.push(
        &json!({
            "brief": {"current_state": [{"text": "Deferred brief", "citations": [deferred_source1]}]},
            "timeline": [{"text": "Deferred timeline", "citations": [deferred_source1]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let deferred_confirm_notice =
        driver::named_text(&QString::from("digestConfirmDeferred"), 0).to_string();
    let deferred_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_result_notice = driver::named_text(&QString::from("aiNoticeText"), 0).to_string();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_scope2 = digest_scope_for(root, "Deferred Project", false);
    let deferred_second_only = deferred_scope2.days.len() == 1
        && deferred_scope2.days[0].date == deferred_day2
        && deferred_scope2.deferred_dates.is_empty();
    let deferred_source2 = deferred_scope2
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("deferred source two");
    stub.push(
        &json!({
            "timeline": [{"text": "Second deferred timeline", "citations": [deferred_source2]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let deferred_confirm_line2 = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let deferred_second_written = {
        let store = Store::open(root.join("lognotes.db")).expect("open deferred store");
        let page = store
            .page_by_name("Deferred Project")
            .expect("page")
            .expect("exists")
            .id;
        let blocks = store.page_blocks_all(page).expect("deferred blocks");
        blocks
            .iter()
            .any(|block| block.content.contains("Second deferred timeline"))
            && blocks.iter().any(|block| {
                block
                    .content
                    .contains(&format!("Last consolidated: [[{deferred_day2}]]"))
            })
    };
    check(
        "deferral names the deferred day, advances only the sent day and the next refresh picks up the rest",
        deferred_scope.deferred_dates == vec![deferred_day2.clone()]
            && deferred_confirm_notice == deferred_notice_expected
            && deferred_confirm_line.contains(&format!("1 source day ({deferred_day1})"))
            && deferred_result_notice.contains(&deferred_notice_expected)
            && deferred_second_only
            && deferred_confirm_line2.contains(&format!("1 source day ({deferred_day2})"))
            && deferred_second_written,
        format!(
            "notice={deferred_confirm_notice:?} expected={deferred_notice_expected:?} line={deferred_confirm_line:?} result={deferred_result_notice:?} second_only={deferred_second_only} line2={deferred_confirm_line2:?} written={deferred_second_written}"
        ),
    );

    // ---- Auto mode with a deferred clause ends every sentence with a period ----------------
    let auto_deferred_day1 = (today_date - chrono::Days::new(13))
        .format("%Y-%m-%d")
        .to_string();
    let auto_deferred_day2 = (today_date - chrono::Days::new(12))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open auto deferred store");
        store.ensure_page("Defer Auto").expect("auto deferred page");
        for date in [&auto_deferred_day1, &auto_deferred_day2] {
            let page = store.ensure_journal_page(date).expect("auto deferred day");
            store
                .insert_block(page, None, &format!("[[Defer Auto]] {}", "a".repeat(9000)))
                .expect("auto deferred source");
        }
    }
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    driver::call_journal(&QString::from("open_page"), &QString::from("Defer Auto"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Defer Auto"
    });
    driver::settle();
    let auto_deferred_scope = digest_scope_for(root, "Defer Auto", false);
    let auto_deferred_source = auto_deferred_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("auto deferred source id");
    stub.push(
        &json!({
            "tasks": [{"text": "Deferred auto task", "citations": [auto_deferred_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    let auto_deferred_expected = format!(
        "Refreshed Defer Auto through {auto_deferred_day1}: 1 task created; 1 source day deferred to the next refresh. Ctrl+Z undoes it."
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until_long(|| note() == auto_deferred_expected);
    driver::settle();
    let auto_deferred_note = note();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| ai_setting("project_digest", "budget_kib") == json!(64));
    check(
        "auto mode joins the deferred clause with a semicolon before the final period and Ctrl+Z",
        auto_deferred_note == auto_deferred_expected,
        format!("note={auto_deferred_note:?} expected={auto_deferred_expected:?}"),
    );

    // ---- Stale sheet refuses Accept, logs Failure and Refresh again starts a usable sheet ----
    let stale_day = (today_date - chrono::Days::new(15))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open stale store");
        let page = store.ensure_page("Stale Project").expect("stale page");
        store
            .insert_block(page, None, "Stale human note")
            .expect("stale note");
        let journal = store.ensure_journal_page(&stale_day).expect("stale day");
        store
            .insert_block(journal, None, "Worked on [[Stale Project]] before")
            .expect("stale source");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Stale Project"));
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Stale Project"
    });
    driver::settle();
    let stale_scope = digest_scope_for(root, "Stale Project", false);
    let stale_source = stale_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("stale source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Before changes", "citations": [stale_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    let stale_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    driver::click_named(&QString::from("aiSend"), 0);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open stale store");
        let journal = store
            .journal_page(&stale_day)
            .expect("page")
            .expect("exists");
        let block = store
            .page_blocks_all(journal.id)
            .expect("blocks")
            .into_iter()
            .find(|block| block.content.contains("Stale Project"))
            .expect("stale source block");
        store
            .update_content(block.id, "Worked on [[Stale Project]] after")
            .expect("change source while the provider is in flight");
    }
    wait_until_long(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.get("stale").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let stale_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let stale_extra = driver::named_text(&QString::from("aiResultExtraAction"), 0).to_string();
    let stale_status = driver::named_text(&QString::from("aiStatus"), 0).to_string();
    let stale_failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Stale Project").ok().flatten()?;
            store
                .ai_run_log()
                .ok()?
                .into_iter()
                .filter(|row| row.feature == "project_digest" && row.subject_id == Some(page.id))
                .max_by_key(|row| row.id)
        })
        .is_some_and(|row| {
            row.outcome == lognotes_core::RunOutcome::Failure
                && row.billed
                && row.accepted_at.is_none()
        });
    let stale_scope2 = digest_scope_for(root, "Stale Project", false);
    let stale_source2 = stale_scope2
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("stale refreshed source");
    stub.push(
        &json!({
            "timeline": [{"text": "After changes", "citations": [stale_source2]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiResultExtraAction"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiConfirmLine"))
            && serde_json::from_str::<Value>(
                &driver::journal_property(&QString::from("ai_sheet")).to_string(),
            )
            .ok()
            .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
            .is_some_and(|generation| generation != stale_generation)
    });
    driver::settle();
    let stale_new_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiTreeList"))
            && serde_json::from_str::<Value>(
                &driver::journal_property(&QString::from("ai_sheet")).to_string(),
            )
            .ok()
            .and_then(|sheet| {
                sheet
                    .get("generation")
                    .and_then(Value::as_u64)
                    .map(|generation| generation == stale_new_generation)
            })
            .unwrap_or(false)
    });
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let stale_refreshed_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Stale Project").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("After changes")),
            )
        })
        .unwrap_or(false);
    check(
        "stale review refuses Accept, logs Failure, and Refresh again carries the new generation through Send and Accept",
        stale_sheet.get("stale").and_then(Value::as_bool) == Some(true)
            && stale_extra == "Refresh again"
            && stale_status == "Nothing was written and Accept is unavailable."
            && stale_failure_logged
            && stale_new_generation != stale_generation
            && stale_refreshed_written,
        format!(
            "stale={:?} extra={stale_extra:?} status={stale_status:?} failure={stale_failure_logged} old_gen={stale_generation} new_gen={stale_new_generation} written={stale_refreshed_written}",
            stale_sheet.get("stale")
        ),
    );

    // ---- Full re-synthesis from a sent result run backs out and sends ----------------------
    let full_result_day = (today_date - chrono::Days::new(17))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open full result store");
        store
            .ensure_page("Full Result Project")
            .expect("full result page");
        let journal = store
            .ensure_journal_page(&full_result_day)
            .expect("full result day");
        store
            .insert_block(journal, None, "Worked on [[Full Result Project]] source")
            .expect("full result source");
    }
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Full Result Project"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("page_name")).to_string() == "Full Result Project"
    });
    driver::settle();
    let full_result_scope = digest_scope_for(root, "Full Result Project", false);
    let full_result_source = full_result_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("full result source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Incremental result", "citations": [full_result_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("projectDigestRefreshButton"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let full_result_generation = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
    .unwrap_or(0);
    let full_result_action = driver::named_text(&QString::from("aiExtraAction"), 0).to_string();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let full_result_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let full_result_send = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiConfirmCancel"), 0);
    wait_until(|| {
        driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    let full_result_back = driver::visible(&QString::from("aiTreeList"))
        && serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.get("generation").and_then(Value::as_u64))
            == Some(full_result_generation);
    stub.push(
        &json!({
            "timeline": [{"text": "Full result written", "citations": [full_result_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let full_result_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Full Result Project").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Full result written")),
            )
        })
        .unwrap_or(false);
    check(
        "Full re-synthesis from a sent result backs out to the result and then sends and accepts",
        full_result_action == "Full re-synthesis…"
            && full_result_line.starts_with("Sending Full Result Project in full: 1 source day (")
            && full_result_send == "Send full re-synthesis"
            && full_result_back
            && full_result_written,
        format!(
            "action={full_result_action:?} line={full_result_line:?} send={full_result_send:?} back={full_result_back} written={full_result_written}"
        ),
    );

    // ---- Refresh all with calls, one failure and a review sheet ---------------------------
    let batch_day1 = (today_date - chrono::Days::new(19))
        .format("%Y-%m-%d")
        .to_string();
    let batch_day2 = (today_date - chrono::Days::new(18))
        .format("%Y-%m-%d")
        .to_string();
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open batch store");
        let ready = store.ensure_page("Batch Ready").expect("batch ready page");
        store
            .insert_block(ready, None, "Batch ready note")
            .expect("batch ready note");
        let ready_day = store
            .ensure_journal_page(&batch_day1)
            .expect("batch ready day");
        store
            .insert_block(ready_day, None, "Worked on [[Batch Ready]]")
            .expect("batch ready source");
        let fail = store.ensure_page("Batch Fail").expect("batch fail page");
        store
            .insert_block(fail, None, "Batch fail note")
            .expect("batch fail note");
        let fail_day = store
            .ensure_journal_page(&batch_day2)
            .expect("batch fail day");
        store
            .insert_block(fail_day, None, "Worked on [[Batch Fail]]")
            .expect("batch fail source");
        let ready_id = store
            .page_by_name("Batch Ready")
            .expect("page")
            .expect("exists")
            .id;
        let fail_id = store
            .page_by_name("Batch Fail")
            .expect("page")
            .expect("exists")
            .id;
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[ready_id, fail_id])
            .expect("batch opt-ins");
    }
    let batch_scope = digest_scope_for(root, "Batch Ready", false);
    let batch_source = batch_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("batch ready source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Batch line", "citations": [batch_source]}]
        })
        .to_string(),
    );
    stub.push_http(401, r#"{"error":{"message":"batch fails"}}"#);
    let _ = stub.request_count();
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let batch_confirm_line = driver::named_text(&QString::from("aiConfirmLine"), 0).to_string();
    let batch_send_label = driver::named_text(&QString::from("aiSend"), 0).to_string();
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.pointer("/batch/settled").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let batch_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let batch_sentence = batch_sheet
        .get("sentence")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_rows = batch_sheet
        .pointer("/batch/rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let batch_ready_row = batch_rows.first().cloned().unwrap_or(Value::Null);
    let batch_fail_row = batch_rows.get(1).cloned().unwrap_or(Value::Null);
    let batch_calls = stub.request_count();
    let batch_failure_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let fail_id = store.page_by_name("Batch Fail").ok().flatten()?.id;
            Some(store.ai_run_log().ok()?.into_iter().rev().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(fail_id)
                    && row.outcome == lognotes_core::RunOutcome::Failure
                    && row.billed
            }))
        })
        .unwrap_or(false);
    let batch_ready_pending = batch_ready_row
        .get("pending_id")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    wait_until(|| {
        let items = ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ready = items.iter().any(|item| {
            item.get("name").and_then(Value::as_str) == Some("Batch Ready")
                && item
                    .get("history")
                    .and_then(Value::as_str)
                    .is_some_and(|line| line.starts_with("Last refresh "))
        });
        let failed = items.iter().any(|item| {
            item.get("name").and_then(Value::as_str) == Some("Batch Fail")
                && item
                    .get("history")
                    .and_then(Value::as_str)
                    .is_some_and(|line| line.ends_with(": failed"))
        });
        ready && failed
    });
    let batch_ready_history = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("name").and_then(Value::as_str) == Some("Batch Ready")
                    && item
                        .get("history")
                        .and_then(Value::as_str)
                        .is_some_and(|line| line.starts_with("Last refresh "))
            })
        });
    let batch_fail_history = ai_feature("project_digest")
        .pointer("/opted_in_projects")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("name").and_then(Value::as_str) == Some("Batch Fail")
                    && item
                        .get("history")
                        .and_then(Value::as_str)
                        .is_some_and(|line| line.ends_with(": failed"))
            })
        });
    driver::call_host(
        &QString::from("openDigestBatchReview"),
        &QString::from(format!("[{batch_ready_pending}]").as_str()),
    );
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_review_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_review_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let page = store.page_by_name("Batch Ready").ok().flatten()?;
            let blocks = store.page_blocks_all(page.id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Batch line")),
            )
        })
        .unwrap_or(false);
    check(
        "Refresh all calls each project, isolates a failure, logs both and opens the ready pending for review",
        batch_confirm_line.starts_with("Sending 2 requests to ")
            && batch_send_label == "Send 2 requests"
            && batch_calls == 2
            && batch_sentence == "Checked 2 projects: 1 ready to review, 1 failed."
            && batch_ready_row.get("state").and_then(Value::as_str) == Some("ready")
            && batch_ready_row
                .get("result_text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with("Ready to review · 1 line"))
            && batch_fail_row.get("state").and_then(Value::as_str) == Some("failed")
            && batch_fail_row
                .get("result_text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with("Failed · "))
            && batch_failure_logged
            && batch_ready_history
            && batch_fail_history
            && batch_review_title == "Project digest · Batch Ready"
            && batch_review_written,
        format!(
            "line={batch_confirm_line:?} send={batch_send_label:?} calls={batch_calls} sentence={batch_sentence:?} ready={batch_ready_row:?} fail={batch_fail_row:?} fail_log={batch_failure_logged} ready_hist={batch_ready_history} fail_hist={batch_fail_history} review_title={batch_review_title:?} review_written={batch_review_written}"
        ),
    );

    // ---- Full from a batch pending sheet closes cleanly and leaves the project schedulable ----
    let batch_full_day = (today_date - chrono::Days::new(28))
        .format("%Y-%m-%d")
        .to_string();
    let batch_full_id = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open batch full store");
        let page = store
            .ensure_page("Batch Pending Full")
            .expect("batch full page");
        store
            .insert_block(page, None, "Batch full human note")
            .expect("batch full note");
        let journal = store
            .ensure_journal_page(&batch_full_day)
            .expect("batch full day");
        store
            .insert_block(journal, None, "Worked on [[Batch Pending Full]]")
            .expect("batch full source");
        let id = store
            .page_by_name("Batch Pending Full")
            .expect("page")
            .expect("exists")
            .id;
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[id])
            .expect("batch full opt-in");
        id
    };
    let batch_full_scope = digest_scope_for(root, "Batch Pending Full", false);
    let batch_full_source = batch_full_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("batch full source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Batch pending base", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(
        &QString::from("startRefreshAllDigest"),
        &QString::from("[]"),
    );
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok()
        .and_then(|sheet| sheet.pointer("/batch/settled").and_then(Value::as_bool))
            == Some(true)
    });
    driver::settle();
    let batch_full_pending_id = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .pointer("/batch/rows/0/pending_id")
            .and_then(Value::as_i64)
    })
    .unwrap_or(0);
    driver::call_host(
        &QString::from("openDigestBatchReview"),
        &QString::from(format!("[{batch_full_pending_id}]").as_str()),
    );
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let batch_pending_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let batch_full_confirm_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    stub.push(
        &json!({
            "timeline": [{"text": "Batch pending full", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        let sheet = serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok();
        sheet.is_some_and(|sheet| {
            sheet.get("mode").and_then(Value::as_str) == Some("result")
                && sheet.get("full").and_then(Value::as_bool) == Some(true)
                && driver::visible(&QString::from("aiTreeList"))
        })
    });
    driver::settle();
    let batch_full_result_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let batch_full_result_kind = batch_full_result_sheet
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let batch_full_result_pending = batch_full_result_sheet
        .get("pending_id")
        .and_then(Value::as_i64);
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","00:00"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("daily")
            && schedule.get("time").and_then(Value::as_str) == Some("00:00")
    });
    stub.push(
        &json!({
            "timeline": [{"text": "Batch full scheduled after close", "citations": [batch_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let batch_full_next_calls = stub.request_count();
    let batch_full_next_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == "project_digest" && pending.subject_id == Some(batch_full_id)
        });
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    check(
        "Full from a batch pending sheet closes cleanly and the next scheduled tick still runs",
        batch_pending_kind == "pending"
            && batch_full_confirm_kind == "manual"
            && batch_full_result_kind == "manual"
            && batch_full_result_pending.is_none()
            && batch_full_next_calls == 1
            && batch_full_next_pending,
        format!(
            "pending_kind={batch_pending_kind:?} confirm_kind={batch_full_confirm_kind:?} result_kind={batch_full_result_kind:?} result_pending={batch_full_result_pending:?} next_calls={batch_full_next_calls} next_pending={batch_full_next_pending}"
        ),
    );

    // ---- Scheduled due runs: review pending, slot consumption, auto, backoff, purge, expiry --
    let seed_scheduled = |name: &str, offset: u64| -> (i64, String, String) {
        let date = (today_date - chrono::Days::new(offset))
            .format("%Y-%m-%d")
            .to_string();
        let mut store = Store::open(root.join("lognotes.db")).expect("open scheduled store");
        let page = store.ensure_page(name).expect("scheduled page");
        store
            .insert_block(page, None, &format!("{name} human note"))
            .expect("scheduled note");
        let journal = store.ensure_journal_page(&date).expect("scheduled day");
        store
            .insert_block(journal, None, &format!("Worked on [[{name}]]"))
            .expect("scheduled source");
        (page, date, name.to_string())
    };
    let (scheduled_id, _scheduled_day, _) = seed_scheduled("Scheduled Project", 23);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","00:00"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("daily")
            && schedule.get("time").and_then(Value::as_str) == Some("00:00")
    });
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_id])
            .expect("scheduled opt-ins");
    }
    let scheduled_scope = digest_scope_for(root, "Scheduled Project", false);
    let scheduled_source = scheduled_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled first line", "citations": [scheduled_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let scheduled_pending_label = ai_state()
        .pointer("/pending_runs/0/label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_no_sheet = !driver::visible(&QString::from("aiTreeList"))
        && !driver::visible(&QString::from("aiConfirmLine"));
    let scheduled_logged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let row = store
                .ai_run_log()
                .ok()?
                .into_iter()
                .rev()
                .find(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(scheduled_id)
                        && row.outcome == lognotes_core::RunOutcome::Success
                })?
                .clone();
            let pending = store.ai_pending_runs().ok()?.into_iter().find(|pending| {
                pending.feature == "project_digest" && pending.subject_id == Some(scheduled_id)
            })?;
            Some((
                row.schedule_period == Some(today.clone()) && row.billed,
                pending.run_id == row.id,
            ))
        })
        .unwrap_or((false, false));
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    let scheduled_strip = driver::named_text(&QString::from("aiPendingStripLabel"), 0).to_string();
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let scheduled_sheet_title = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiAccept"), 0);
    wait_until(|| !driver::visible(&QString::from("aiTreeList")));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    let scheduled_accepted =
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                store.ai_run_log().ok()?.into_iter().rev().find(|row| {
                    row.feature == "project_digest" && row.subject_id == Some(scheduled_id)
                })
            })
            .is_some_and(|row| row.accepted_at.is_some() && row.complete == Some(true));
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    driver::wait_ms(400);
    let scheduled_consumed = stub.request_count() == 0
        && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0);
    check(
        "a scheduled daily run prepares one pending sheet for the slot, accepts it and consumes the slot",
        scheduled_pending_label == "Project digest · Scheduled Project"
            && scheduled_no_sheet
            && scheduled_logged == (true, true)
            && scheduled_strip == "AI · Project digest is ready to review"
            && scheduled_sheet_title == "Project digest · Scheduled Project"
            && scheduled_accepted
            && scheduled_consumed,
        format!(
            "label={scheduled_pending_label:?} no_sheet={scheduled_no_sheet} logged={scheduled_logged:?} strip={scheduled_strip:?} title={scheduled_sheet_title:?} accepted={scheduled_accepted} consumed={scheduled_consumed}"
        ),
    );

    // ---- Full from a scheduled pending sheet closes cleanly and later slots still run ----
    let (scheduled_full_id, _scheduled_full_day, _) = seed_scheduled("Scheduled Pending Full", 29);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled full opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_full_id])
            .expect("scheduled full opt-ins");
    }
    let scheduled_full_scope = digest_scope_for(root, "Scheduled Pending Full", false);
    let scheduled_full_source = scheduled_full_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled full source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled pending base", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    let scheduled_pending_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    driver::click_named(&QString::from("aiExtraAction"), 0);
    wait_until(|| driver::visible(&QString::from("aiConfirmLine")));
    driver::settle();
    let scheduled_full_confirm_kind = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .ok()
    .and_then(|sheet| {
        sheet
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
    .unwrap_or_default();
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled pending full", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    driver::click_named(&QString::from("aiSend"), 0);
    wait_until(|| {
        let sheet = serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("ai_sheet")).to_string(),
        )
        .ok();
        sheet.is_some_and(|sheet| {
            sheet.get("mode").and_then(Value::as_str) == Some("result")
                && sheet.get("full").and_then(Value::as_bool) == Some(true)
                && driver::visible(&QString::from("aiTreeList"))
        })
    });
    driver::settle();
    let scheduled_full_result_sheet: Value = serde_json::from_str::<Value>(
        &driver::journal_property(&QString::from("ai_sheet")).to_string(),
    )
    .unwrap_or(Value::Null);
    let scheduled_full_result_kind = scheduled_full_result_sheet
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let scheduled_full_result_pending = scheduled_full_result_sheet
        .get("pending_id")
        .and_then(Value::as_i64);
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && !driver::visible(&QString::from("aiConfirmLine"))
    });
    driver::settle();
    // A weekly slot is a different key from the consumed daily slot, so the tick must run even
    // in the same session and on the same local day.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","weekly"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("weekly")
    });
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled full next weekly", "citations": [scheduled_full_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let scheduled_full_next_calls = stub.request_count();
    let scheduled_full_next_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == "project_digest" && pending.subject_id == Some(scheduled_full_id)
        });
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiPendingStrip")));
    driver::click_named(&QString::from("aiPendingStrip"), 0);
    wait_until(|| driver::visible(&QString::from("aiTreeList")));
    driver::settle();
    driver::click_named(&QString::from("aiCancel"), 0);
    wait_until(|| {
        !driver::visible(&QString::from("aiTreeList"))
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","daily"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("daily")
    });
    check(
        "Full from a scheduled pending sheet closes cleanly and the next scheduled slot still runs",
        scheduled_pending_kind == "pending"
            && scheduled_full_confirm_kind == "manual"
            && scheduled_full_result_kind == "manual"
            && scheduled_full_result_pending.is_none()
            && scheduled_full_next_calls == 1
            && scheduled_full_next_pending,
        format!(
            "pending_kind={scheduled_pending_kind:?} confirm_kind={scheduled_full_confirm_kind:?} result_kind={scheduled_full_result_kind:?} result_pending={scheduled_full_result_pending:?} next_calls={scheduled_full_next_calls} next_pending={scheduled_full_next_pending}"
        ),
    );

    // Scheduled auto mode applies behind the scenes without a pending sheet.
    let (scheduled_auto_id, _, _) = seed_scheduled("Scheduled Auto", 24);
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","auto"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("auto"));
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("scheduled auto opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[scheduled_auto_id])
            .expect("scheduled auto opt-ins");
    }
    let scheduled_auto_scope = digest_scope_for(root, "Scheduled Auto", false);
    let scheduled_auto_source = scheduled_auto_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("scheduled auto source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Scheduled auto line", "citations": [scheduled_auto_source]}]
        })
        .to_string(),
    );
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                Some(store.ai_run_log().ok()?.into_iter().any(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(scheduled_auto_id)
                        && row.outcome == lognotes_core::RunOutcome::Success
                        && row.accepted_at.is_some()
                }))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let scheduled_auto_written = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let blocks = store.page_blocks_all(scheduled_auto_id).ok()?;
            Some(
                blocks
                    .iter()
                    .any(|block| block.content.contains("Scheduled auto line")),
            )
        })
        .unwrap_or(false);
    let scheduled_auto_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| pending.subject_id == Some(scheduled_auto_id));
    let scheduled_auto_sheet = driver::visible(&QString::from("aiTreeList"))
        || driver::visible(&QString::from("aiConfirmLine"));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    wait_until(|| ai_setting("project_digest", "mode") == json!("review"));
    check(
        "a scheduled auto run applies behind the scenes without a pending sheet",
        scheduled_auto_written && !scheduled_auto_pending && !scheduled_auto_sheet,
        format!(
            "written={scheduled_auto_written} pending={scheduled_auto_pending} sheet={scheduled_auto_sheet}"
        ),
    );

    // A scheduled failure logs Failure, writes no pending and backs off the next tick.
    let (backoff_id, _, _) = seed_scheduled("Backoff Project", 25);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("backoff opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[backoff_id])
            .expect("backoff opt-ins");
    }
    let _ = stub.request_count();
    stub.push_http(401, r#"{"error":{"message":"scheduled fails"}}"#);
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| {
                Some(store.ai_run_log().ok()?.into_iter().any(|row| {
                    row.feature == "project_digest"
                        && row.subject_id == Some(backoff_id)
                        && row.outcome == lognotes_core::RunOutcome::Failure
                        && row.billed
                }))
            })
            .unwrap_or(false)
    });
    driver::settle();
    let backoff_first_calls = stub.request_count();
    let backoff_pending = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_pending_runs().ok())
        .unwrap_or_default()
        .iter()
        .any(|pending| pending.subject_id == Some(backoff_id));
    let _ = stub.request_count();
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    driver::wait_ms(400);
    let backoff_retry_calls = stub.request_count();
    let backoff_rows = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.ai_run_log().ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|row| row.feature == "project_digest" && row.subject_id == Some(backoff_id))
        .count();
    wait_until(|| {
        ai_feature("project_digest")
            .pointer("/opted_in_projects")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.iter().any(|item| {
                    item.get("name").and_then(Value::as_str) == Some("Backoff Project")
                        && item
                            .get("history")
                            .and_then(Value::as_str)
                            .is_some_and(|line| line.ends_with(": failed"))
                })
            })
    });
    check(
        "a scheduled failure logs Failure, prepares no pending and backs off the next tick",
        backoff_first_calls == 1
            && !backoff_pending
            && backoff_retry_calls == 0
            && backoff_rows == 1,
        format!(
            "first={backoff_first_calls} pending={backoff_pending} retry={backoff_retry_calls} rows={backoff_rows}"
        ),
    );

    // Turning the feature off with a pending project digest purges it with the shared modal.
    let (purge_id, _, _) = seed_scheduled("Purge Project", 26);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("purge opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[purge_id])
            .expect("purge opt-ins");
    }
    let purge_scope = digest_scope_for(root, "Purge Project", false);
    let purge_source = purge_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("purge source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Purge pending line", "citations": [purge_source]}]
        })
        .to_string(),
    );
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeaturesButton"), 0);
    driver::settle();
    wait_until(|| driver::visible(&QString::from("aiBackButton")));
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 600.0);
    driver::settle();
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    let purge_body = driver::named_text(&QString::from("aiPurgeBody"), 0).to_string();
    driver::click_named(&QString::from("aiPurgeCancel"), 0);
    driver::settle();
    let purge_kept = ai_feature("project_digest")
        .get("enabled")
        .and_then(Value::as_bool)
        == Some(true)
        && ai_state().get("pending_total").and_then(Value::as_u64) == Some(1);
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| driver::visible(&QString::from("aiPurgeContent")));
    driver::click_named(&QString::from("aiPurgeConfirm"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
            && ai_state().get("pending_total").and_then(Value::as_u64) == Some(0)
    });
    driver::settle();
    let purge_purged = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| {
            let pending_left = store
                .ai_pending_runs()
                .ok()?
                .iter()
                .any(|pending| pending.subject_id == Some(purge_id));
            let purged_row = store.ai_run_log().ok()?.into_iter().rev().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(purge_id)
                    && row.outcome == lognotes_core::RunOutcome::Purged
            });
            Some(!pending_left && purged_row)
        })
        .unwrap_or(false);
    driver::click_named(&QString::from("aiFeatureSwitch_project_digest"), 0);
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(true)
    });
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("aiBackButton"), 0);
    driver::settle();
    wait_until(|| !driver::visible(&QString::from("aiBackButton")));
    driver::close_settings();
    driver::settle();
    check(
        "turning Project digest off purges its pending sheet behind the shared modal and logs purged",
        purge_body
            == "1 unreviewed result from Project digest will be deleted. Your notes, accepted results and run history stay."
            && purge_kept
            && purge_purged,
        format!("body={purge_body:?} kept={purge_kept} purged={purge_purged}"),
    );

    // Expiry transitions the unaccepted success row and clears the pending sheet.
    let (expiry_id, _, _) = seed_scheduled("Expiry Project", 27);
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("expiry opt-in store");
        lognotes_core::ai::project_digest::set_opt_in_ids(&mut store, &[expiry_id])
            .expect("expiry opt-ins");
    }
    let expiry_scope = digest_scope_for(root, "Expiry Project", false);
    let expiry_source = expiry_scope
        .days
        .first()
        .and_then(|day| day.blocks.first())
        .map(|block| block.source_id.clone())
        .expect("expiry source id");
    stub.push(
        &json!({
            "timeline": [{"text": "Expiry pending line", "citations": [expiry_source]}]
        })
        .to_string(),
    );
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(1));
    driver::settle();
    let future = (chrono::Local::now().with_timezone(&chrono::Utc) + chrono::Duration::days(8))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let expiry_result = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|mut store| {
            let expired = store.expire_ai_pending(&future).ok()?;
            let pending_left = store
                .ai_pending_runs()
                .ok()?
                .iter()
                .any(|pending| pending.subject_id == Some(expiry_id));
            let expired_row = store.ai_run_log().ok()?.into_iter().any(|row| {
                row.feature == "project_digest"
                    && row.subject_id == Some(expiry_id)
                    && row.outcome == lognotes_core::RunOutcome::Expired
            });
            Some((expired, !pending_left, expired_row))
        })
        .unwrap_or((0, false, false));
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.mode","manual"]"#),
    );
    wait_until(|| {
        ai_setting("project_digest", "schedule")
            .get("mode")
            .and_then(Value::as_str)
            == Some("manual")
    });
    driver::call_host(&QString::from("refreshAiSchedule"), &QString::from("[]"));
    wait_until(|| ai_state().get("pending_total").and_then(Value::as_u64) == Some(0));
    driver::settle();
    check(
        "expiring a pending project digest logs expired and clears the pending sheet",
        expiry_result == (1, true, true),
        format!("expired={expiry_result:?}"),
    );

    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.day","mon"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.schedule.time","08:00"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.mode","review"]"#),
    );
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.budget_kib","64"]"#),
    );
    wait_until(|| {
        let schedule = ai_setting("project_digest", "schedule");
        schedule.get("mode").and_then(Value::as_str) == Some("manual")
            && schedule.get("time").and_then(Value::as_str) == Some("08:00")
            && ai_setting("project_digest", "mode") == json!("review")
            && ai_setting("project_digest", "budget_kib") == json!(64)
    });
    // Turn the feature off and restore the provider config.
    driver::call_host(
        &QString::from("setAiSetting"),
        &QString::from(r#"["ai.feature.project_digest.enabled","false"]"#),
    );
    wait_until(|| {
        ai_feature("project_digest")
            .get("enabled")
            .and_then(Value::as_bool)
            == Some(false)
    });
    driver::settle();
    let hidden_off = !driver::visible(&QString::from("projectDigestRefreshButton"));
    check(
        "turning Project digest off hides the page header entry",
        hidden_off,
        format!("hidden={hidden_off}"),
    );
    if driver::visible(&QString::from("aiBackButton")) {
        driver::click_named(&QString::from("aiBackButton"), 0);
        driver::settle();
    }
    driver::close_settings();
    driver::settle();
    // Remove the pages and journal blocks this scenario seeded so the later remote-work and
    // navigation statistics read the same graph they did before it.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open cleanup store");
        let owned_pages = [
            "Digest Project",
            "Empty Digest",
            "Auto Digest",
            "Tiny Budget",
            "Clear Brief Project",
            "Duplicate Digest",
            "Full Budget",
            "Deferred Project",
            "Defer Auto",
            "Stale Project",
            "Full Result Project",
            "Batch Ready",
            "Batch Fail",
            "Batch Pending Full",
            "Scheduled Project",
            "Scheduled Pending Full",
            "Scheduled Auto",
            "Backoff Project",
            "Purge Project",
            "Expiry Project",
        ];
        let pages = store.pages().expect("pages");
        for page in pages
            .iter()
            .filter(|page| page.kind == lognotes_core::PageKind::Journal)
        {
            let blocks = store.page_blocks_all(page.id).expect("blocks");
            for block in blocks
                .into_iter()
                .filter(|block| owned_pages.iter().any(|name| block.content.contains(name)))
            {
                if store.page_of_block(block.id).is_ok() {
                    let _ = store.delete_block(block.id);
                }
            }
        }
        for name in owned_pages {
            if let Ok(Some(page)) = store.page_by_name(name) {
                let _ = store.delete_page(page.id);
            }
        }
        let _ = store.set_setting("ai.feature.project_digest.projects", "[]");
    }
    let _ = std::fs::remove_file(&config_path);
    if saved_config.exists() {
        let _ = std::fs::rename(&saved_config, &config_path);
    }
}

pub(super) fn start_day_close_stub() -> DayCloseStub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the day close stub");
    let port = listener.local_addr().expect("the stub's address").port();
    let (tx, seen) = std::sync::mpsc::channel();
    let replies = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    let replies_thread = std::sync::Arc::clone(&replies);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("the day close request");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .expect("a read timeout");
            let request = read_http_request(&mut stream);
            // Record the request before waiting on the reply, so the test can assert exactly one call.
            let _ = tx.send(request);
            let reply = replies_thread
                .lock()
                .expect("stub replies")
                .pop_front()
                .unwrap_or_else(|| DayCloseReply::Chat("{}".to_string()));
            std::thread::sleep(std::time::Duration::from_millis(500));
            match reply {
                DayCloseReply::Close => {
                    drop(stream);
                }
                DayCloseReply::Http { status, body } => {
                    let reason = match status {
                        200 => "OK",
                        401 => "Unauthorized",
                        _ => "Error",
                    };
                    write!(
                        stream,
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("the day close reply");
                    stream.flush().expect("flush");
                }
                DayCloseReply::Chat(content) => {
                    let body = json!({"choices": [{"message": {"content": content}}]}).to_string();
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .expect("the day close reply");
                    stream.flush().expect("flush");
                }
            }
        }
    });
    DayCloseStub {
        port,
        seen,
        replies,
    }
}

pub(super) fn day_close_title(date: &str) -> String {
    use chrono::Datelike;
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").expect("a day close date");
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "Day close · {} {} {}",
        parsed.day(),
        months[(parsed.month() - 1) as usize],
        parsed.year()
    )
}

pub(super) fn shortcuts_has_close_line() -> bool {
    for index in 0..80 {
        if driver::named_text(&QString::from("shortcutsText"), index)
            .to_string()
            .contains("Close the day of the block you are in")
        {
            return true;
        }
    }
    false
}

pub(super) fn slash_menu_offers_close() -> bool {
    if !driver::visible(&QString::from("slashMenu")) {
        return false;
    }
    for index in 0..16 {
        let name = driver::accessible(&QString::from("slashRow"), index, &QString::from("name"))
            .to_string();
        if name == "Close the day" {
            return true;
        }
        if name.is_empty() || name == "<no item>" {
            break;
        }
    }
    false
}

pub(super) struct DumpStub {
    pub(super) port: u16,
    pub(super) seen: std::sync::mpsc::Receiver<String>,
}

pub(super) fn start_dump_stub() -> DumpStub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the dump stub");
    let port = listener.local_addr().expect("the stub's address").port();
    let (tx, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("the dump request");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .expect("a read timeout");
            let request = read_http_request(&mut stream);
            let content = r#"{"children":[{"text":"call the dentist","marker":"TODO","scheduled":"2026-12-01","children":[{"text":"book the appointment"}]}]}"#;
            let body = json!({"choices": [{"message": {"content": content}}]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("the reply");
            stream.flush().expect("flush");
            let _ = tx.send(request);
        }
    });
    DumpStub { port, seen }
}

pub(super) fn write_dump_config(root: &std::path::Path, port: u16) {
    let config = json!({
        "base_url": format!("http://127.0.0.1:{port}"),
        "model": "livetest",
        "headers": {"Authorization": "Bearer livetest"},
        "session": {"header": "x-opencode-session", "id": "livetest"}
    });
    std::fs::write(root.join("lognotes-ai.json"), config.to_string())
        .expect("write the AI settings");
}

pub(super) fn read_http_request(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let body_start = loop {
        let read = stream.read(&mut chunk).expect("the request headers");
        assert!(read > 0, "the client closed before the headers ended");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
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
